/*
 * Linux ext4 descriptor comparison. No path is opened and no file is read.
 * No arguments: FD 0 is the authorized original, FD 2 the saved root.
 * Reply: big-endian u64 inode and u32 ext4 allocation generation.
 * --saved-root: FD 0 is the saved directory. Reply: two big-endian
 * u32 filesystem ID words followed by the directory's inode/generation.
 * Root evidence alone cannot distinguish a block-level clone or restore.
 */
#define _GNU_SOURCE
#include <fcntl.h>
#include <linux/fs.h>
#include <linux/magic.h>
#include <stdint.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <sys/vfs.h>
#include <unistd.h>

static void store_u32(unsigned char *output, uint32_t value) {
    for (unsigned int i = 0; i < 4; ++i) {
        output[i] = (unsigned char)(value >> ((3 - i) * 8));
    }
}

static int encode_identity(int descriptor, uint64_t inode, unsigned char *output) {
    /* Linux ext4 writes a 32-bit allocation generation. */
    union { uint32_t version; long storage; } generation = {0};
    if (ioctl(descriptor, FS_IOC_GETVERSION, &generation) != 0) {
        return 1;
    }
    for (unsigned int i = 0; i < 8; ++i) {
        output[i] = (unsigned char)(inode >> ((7 - i) * 8));
    }
    store_u32(output + 8, generation.version);
    return 0;
}

static int saved_root(void) {
    struct statx root = {0};
    struct statfs fs = {0};
    const unsigned int required = STATX_TYPE | STATX_INO | STATX_MNT_ID;
    if (statx(STDIN_FILENO, "", AT_EMPTY_PATH, required, &root) != 0 ||
        (root.stx_mask & required) != required || !S_ISDIR(root.stx_mode) ||
        fstatfs(STDIN_FILENO, &fs) != 0 || fs.f_type != EXT4_SUPER_MAGIC) {
        return 1;
    }
    unsigned char evidence[20];
    uint32_t filesystem[2];
    _Static_assert(sizeof filesystem == sizeof fs.f_fsid, "Linux filesystem ID size");
    memcpy(filesystem, &fs.f_fsid, sizeof filesystem);
    store_u32(evidence, filesystem[0]);
    store_u32(evidence + 4, filesystem[1]);
    if (encode_identity(STDIN_FILENO, root.stx_ino, evidence + 8) != 0) {
        return 1;
    }
    return write(STDOUT_FILENO, evidence, sizeof evidence) != sizeof evidence;
}

static int original(void) {
    struct statx file = {0};
    struct statx root = {0};
    struct statfs fs = {0};
    const unsigned int required = STATX_TYPE | STATX_INO | STATX_MNT_ID;
    if (statx(STDIN_FILENO, "", AT_EMPTY_PATH, required, &file) != 0 ||
        statx(STDERR_FILENO, "", AT_EMPTY_PATH, required, &root) != 0 ||
        (file.stx_mask & required) != required ||
        (root.stx_mask & required) != required ||
        !S_ISREG(file.stx_mode) || !S_ISDIR(root.stx_mode) ||
        file.stx_mnt_id != root.stx_mnt_id ||
        file.stx_dev_major != root.stx_dev_major ||
        file.stx_dev_minor != root.stx_dev_minor ||
        fstatfs(STDIN_FILENO, &fs) != 0 || fs.f_type != EXT4_SUPER_MAGIC) {
        return 1;
    }
    unsigned char evidence[12];
    if (encode_identity(STDIN_FILENO, file.stx_ino, evidence) != 0) {
        return 1;
    }
    return write(STDOUT_FILENO, evidence, sizeof evidence) != sizeof evidence;
}

int main(int argc, char **argv) {
    if (argc == 1) {
        return original();
    }
    if (argc == 2 && strcmp(argv[1], "--saved-root") == 0) {
        return saved_root();
    }
    return 1;
}
