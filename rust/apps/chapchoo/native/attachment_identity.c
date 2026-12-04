/*
 * Linux ext4 descriptor comparison. No path is opened and no file is read.
 * FD 0 is the already-authorized original, FD 2 is the saved volume root.
 * Output: network-order u64 inode and u32 ext4 allocation generation.
 */
#define _GNU_SOURCE
#include <fcntl.h>
#include <linux/fs.h>
#include <linux/magic.h>
#include <stdint.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <sys/vfs.h>
#include <unistd.h>

int main(void) {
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
    /* Linux ext4 writes a 32-bit allocation generation. */
    union { uint32_t version; long storage; } generation = {0};
    if (ioctl(STDIN_FILENO, FS_IOC_GETVERSION, &generation) != 0) {
        return 1;
    }
    unsigned char evidence[12];
    const uint64_t inode = file.stx_ino;
    const uint32_t version = generation.version;
    for (unsigned int i = 0; i < 8; ++i) {
        evidence[i] = (unsigned char)(inode >> ((7 - i) * 8));
    }
    for (unsigned int i = 0; i < 4; ++i) {
        evidence[8 + i] = (unsigned char)(version >> ((3 - i) * 8));
    }
    return write(STDOUT_FILENO, evidence, sizeof evidence) != sizeof evidence;
}
