#include <stdint.h>
#include <string.h>
#include <sys/attr.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <unistd.h>

struct volume_uuid_result {
    uint32_t length;
    attribute_set_t returned;
    uint8_t uuid[16];
};

static int apfs_uuid(int fd, uint8_t uuid[16]) {
    struct attrlist attributes = {
        .bitmapcount = ATTR_BIT_MAP_COUNT,
        .commonattr = ATTR_CMN_RETURNED_ATTRS,
        .volattr = ATTR_VOL_INFO | ATTR_VOL_UUID,
    };
    struct volume_uuid_result value = {0};
    const uint8_t absent[16] = {0};
    if (fgetattrlist(fd, &attributes, &value, sizeof(value), 0) != 0 ||
        value.length != sizeof(value) ||
        !(value.returned.volattr & ATTR_VOL_UUID) ||
        memcmp(value.uuid, absent, sizeof(value.uuid)) == 0) {
        return 0;
    }
    memcpy(uuid, value.uuid, sizeof(value.uuid));
    return 1;
}

static void write_big_endian(uint8_t *output, size_t size, uint64_t value) {
    for (size_t index = size; index > 0; --index) {
        output[index - 1] = (uint8_t)(value & UINT64_C(255));
        value >>= 8;
    }
}

/* The caller inherits only the already opened file and its workspace. */
int main(int argc, char **argv) {
    struct stat root, file;
    struct statfs root_mount, file_mount;
    uint8_t root_uuid[16], evidence[36];
    if (argc == 2 && strcmp(argv[1], "--workspace") == 0) {
        if (fstat(STDIN_FILENO, &root) != 0 || !S_ISDIR(root.st_mode) ||
            fstatfs(STDIN_FILENO, &root_mount) != 0 ||
            strcmp(root_mount.f_fstypename, "apfs") != 0 ||
            !apfs_uuid(STDIN_FILENO, root_uuid)) {
            return 1;
        }
        return write(STDOUT_FILENO, root_uuid, sizeof(root_uuid)) == (ssize_t)sizeof(root_uuid) ? 0 : 1;
    }
    if (argc != 1) {
        return 1;
    }
    if (fstat(STDERR_FILENO, &root) != 0 || !S_ISDIR(root.st_mode) ||
        fstat(STDIN_FILENO, &file) != 0 || !S_ISREG(file.st_mode) ||
        fstatfs(STDERR_FILENO, &root_mount) != 0 ||
        fstatfs(STDIN_FILENO, &file_mount) != 0 ||
        strcmp(root_mount.f_fstypename, "apfs") != 0 ||
        strcmp(file_mount.f_fstypename, "apfs") != 0 ||
        memcmp(&root_mount.f_fsid, &file_mount.f_fsid, sizeof(root_mount.f_fsid)) != 0 ||
        !apfs_uuid(STDERR_FILENO, root_uuid) || !apfs_uuid(STDIN_FILENO, evidence) ||
        memcmp(root_uuid, evidence, sizeof(root_uuid)) != 0 ||
        file.st_ino == 0 || file.st_birthtimespec.tv_sec <= 0 ||
        file.st_birthtimespec.tv_nsec < 0 || file.st_birthtimespec.tv_nsec >= 1000000000) {
        return 1;
    }
    write_big_endian(evidence + 16, 8, file.st_ino);
    write_big_endian(evidence + 24, 8, (uint64_t)file.st_birthtimespec.tv_sec);
    write_big_endian(evidence + 32, 4, (uint64_t)file.st_birthtimespec.tv_nsec);
    return write(STDOUT_FILENO, evidence, sizeof(evidence)) == (ssize_t)sizeof(evidence) ? 0 : 1;
}
