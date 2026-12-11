#ifndef APERTURECUT_EDITOR_LEASE_H
#define APERTURECUT_EDITOR_LEASE_H

#include <errno.h>
#include <fcntl.h>
#include <stdbool.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <unistd.h>

// Swift's Darwin overlay resolves flock as a struct. Let Clang use the
// platform declaration and return errno before another syscall can change it.
static inline int apertureTryLock(int fd, int kind) {
    int result;
    do {
        result = flock(fd, kind | LOCK_NB);
    } while (result < 0 && errno == EINTR);
    return result == 0 ? 0 : errno;
}

static inline bool apertureEditorLeaseMatches(int fd, const char *path) {
    struct stat held, named;
    if (fstat(fd, &held) != 0 || !S_ISREG(held.st_mode) ||
        held.st_uid != geteuid() || held.st_nlink != 1) {
        return false;
    }

    // A bare LOCK_EX would also grant a lease on a previously unlocked file.
    // An independent reader must first find a conflicting exclusive lock.
    int reader = open(path, O_RDONLY | O_NONBLOCK | O_NOFOLLOW | O_CLOEXEC);
    if (reader < 0) return false;
    bool occupied = fstat(reader, &named) == 0 && S_ISREG(named.st_mode) &&
        held.st_dev == named.st_dev && held.st_ino == named.st_ino &&
        apertureTryLock(reader, LOCK_SH) == EWOULDBLOCK;
    if (close(reader) != 0 || !occupied) return false;

    // Only the inherited editor description may reassert that lock.
    // Never unlock it: the editor must retain it after the helper exits.
    return apertureTryLock(fd, LOCK_EX) == 0;
}

#endif
