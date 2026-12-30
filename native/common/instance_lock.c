// One lock per user for "only one GearApp": the system lets go of it when the program ends, however it ends.
// Windows has a mutex of its own, see native/windows/instance.c.
#include <stdint.h>

#ifdef _WIN32

int32_t gearapp_instance_lock(const uint8_t *path, uint64_t len) { (void)path; (void)len; return -2; }
void gearapp_instance_unlock(int32_t fd) { (void)fd; }

#else

#include <errno.h>
#include <fcntl.h>
#include <string.h>
#include <sys/file.h>
#include <unistd.h>

// What to give back to gearapp_instance_unlock; -1 while another GearApp has it, -2 where there are no locks.
int32_t gearapp_instance_lock(const uint8_t *path, uint64_t len) {
    char name[4096];
    if (!len || len >= sizeof name) return -2;
    memcpy(name, path, len);
    name[len] = 0;
    int fd = open(name, O_RDWR | O_CREAT | O_CLOEXEC | O_NOFOLLOW, 0600);
    if (fd < 0) return -2;
    if (flock(fd, LOCK_EX | LOCK_NB) == 0) return fd;
    int why = errno;
    close(fd);
    return why == EWOULDBLOCK ? -1 : -2;
}

// The file stays: removing it would let two others lock different files of the same name.
void gearapp_instance_unlock(int32_t fd) { if (fd >= 0) close(fd); }

#endif
