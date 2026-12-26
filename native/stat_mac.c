// Intel Macs only. libSystem has two of each of these there: the plain names fill the struct of before
// macOS 10.6, the ones that end in $INODE64 the struct everybody uses today. Blood 0.0.22 calls the plain
// ones and reads today's struct, so a folder is no folder to it and nothing gets saved
// (anomalyco/blood#2386, fixed after 0.0.22). The header below already means the new ones, so the plain
// names are given to these and pass on what Blood asks. Goes away with the next Blood.
#if defined(__APPLE__) && defined(__x86_64__)
#include <sys/stat.h>

int gearapp_stat(const char *path, struct stat *st) __asm__("_stat");
int gearapp_lstat(const char *path, struct stat *st) __asm__("_lstat");
int gearapp_fstat(int fd, struct stat *st) __asm__("_fstat");
int gearapp_fstatat(int dir, const char *path, struct stat *st, int flags) __asm__("_fstatat");

int gearapp_stat(const char *path, struct stat *st) { return stat(path, st); }
int gearapp_lstat(const char *path, struct stat *st) { return lstat(path, st); }
int gearapp_fstat(int fd, struct stat *st) { return fstat(fd, st); }
int gearapp_fstatat(int dir, const char *path, struct stat *st, int flags) { return fstatat(dir, path, st, flags); }
#else
typedef int gearapp_nothing_to_do_here;
#endif
