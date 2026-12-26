// Windows side of `posix_bridge.c`: the same symbols with the same Linux ABI the VM speaks (open flags, `stat`
// mode bits, `-errno` numbers). Paths arrive as UTF-8. Descriptors from `JVM_WIN_SOCKET_BASE` up are sockets
// and belong to `windows_net.c`. What Windows cannot do returns -ENOSYS, which Java sees as an error.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <winioctl.h>
#include <psapi.h>
#include <fcntl.h>
#include <io.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define JVM_WIN_SOCKET_BASE 0x40000000
#define PATH_CHARS 4096

enum {
    L_ENOENT = 2, L_EIO = 5, L_EBADF = 9, L_EAGAIN = 11, L_ENOMEM = 12, L_EACCES = 13, L_EBUSY = 16,
    L_EEXIST = 17, L_EXDEV = 18, L_ENOTDIR = 20, L_EISDIR = 21, L_EINVAL = 22, L_ENOSPC = 28,
    L_ENAMETOOLONG = 36, L_ENOSYS = 38, L_ENOTEMPTY = 39,
};

int64_t jvm_win_socket_close(int32_t fd);
int64_t jvm_win_socket_read(int32_t fd, uint8_t *buf, size_t len);
int64_t jvm_win_socket_write(int32_t fd, const uint8_t *buf, size_t len);
int64_t jvm_win_socket_available(int32_t fd);

static int64_t fail_with(DWORD error) {
    switch (error) {
        case ERROR_FILE_NOT_FOUND: case ERROR_PATH_NOT_FOUND: case ERROR_INVALID_NAME:
        case ERROR_BAD_NETPATH: return -L_ENOENT;
        case ERROR_ACCESS_DENIED: return -L_EACCES;
        case ERROR_SHARING_VIOLATION: case ERROR_LOCK_VIOLATION: case ERROR_BUSY: return -L_EBUSY;
        case ERROR_FILE_EXISTS: case ERROR_ALREADY_EXISTS: return -L_EEXIST;
        case ERROR_DIR_NOT_EMPTY: return -L_ENOTEMPTY;
        case ERROR_DIRECTORY: return -L_ENOTDIR;
        case ERROR_NOT_SAME_DEVICE: return -L_EXDEV;
        case ERROR_DISK_FULL: return -L_ENOSPC;
        case ERROR_INVALID_HANDLE: return -L_EBADF;
        case ERROR_NOT_ENOUGH_MEMORY: case ERROR_OUTOFMEMORY: return -L_ENOMEM;
        case ERROR_INVALID_PARAMETER: return -L_EINVAL;
        case ERROR_NOT_SUPPORTED: return -L_ENOSYS;
        default: return -L_EIO;
    }
}

static int64_t last_error(void) { return fail_with(GetLastError()); }
static int64_t ok_or_error(BOOL ok) { return ok ? 0 : last_error(); }

static int wpath(const uint8_t *p, size_t len, WCHAR *out) {
    if (len == 0) return -L_ENOENT;
    int n = MultiByteToWideChar(CP_UTF8, 0, (const char *)p, (int)len, out, PATH_CHARS - 1);
    if (n <= 0) return -L_ENAMETOOLONG;
    out[n] = 0;
    return 0;
}

#define PATH(name, p, len)                 \
    WCHAR name[PATH_CHARS];                \
    do {                                   \
        int rc_ = wpath((p), (len), name); \
        if (rc_ < 0) return rc_;           \
    } while (0)

static int utf8_out(const WCHAR *s, int chars, uint8_t *out, size_t cap) {
    int n = WideCharToMultiByte(CP_UTF8, 0, s, chars, (char *)out, (int)cap, NULL, NULL);
    return n > 0 ? n : -L_ENAMETOOLONG;
}

static HANDLE handle_of(int32_t fd) {
    if (fd < 0 || fd >= JVM_WIN_SOCKET_BASE) return INVALID_HANDLE_VALUE;
    return (HANDLE)_get_osfhandle(fd);
}

#define HANDLE_OR_FAIL(h, fd)    \
    HANDLE h = handle_of(fd);    \
    if (h == INVALID_HANDLE_VALUE) return -L_EBADF

// Linux `open` flags: access mode in the low two bits, then O_CREAT 0100, O_EXCL 0200, O_TRUNC 01000,
// O_APPEND 02000, O_DSYNC 010000, O_SYNC 04000000.
int64_t jvm_posix_open(const uint8_t *p, size_t len, int32_t flags, int32_t mode) {
    PATH(path, p, len);
    int access = flags & 3;
    DWORD want = access == 0 ? GENERIC_READ : access == 1 ? GENERIC_WRITE : GENERIC_READ | GENERIC_WRITE;
    int create = flags & 0100, excl = flags & 0200, trunc = flags & 01000, append = flags & 02000;
    if (append) want = (want & ~GENERIC_WRITE) | FILE_GENERIC_WRITE & ~FILE_WRITE_DATA;
    DWORD how = create ? (excl ? CREATE_NEW : trunc ? CREATE_ALWAYS : OPEN_ALWAYS)
                       : (trunc ? TRUNCATE_EXISTING : OPEN_EXISTING);
    DWORD attributes = FILE_ATTRIBUTE_NORMAL | FILE_FLAG_BACKUP_SEMANTICS;
    if (create && !(mode & 0200)) attributes |= FILE_ATTRIBUTE_READONLY;
    if (flags & (010000 | 04000000)) attributes |= FILE_FLAG_WRITE_THROUGH;
    HANDLE h = CreateFileW(path, want, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, how,
                           attributes, NULL);
    if (h == INVALID_HANDLE_VALUE) return last_error();
    int fd = _open_osfhandle((intptr_t)h, _O_BINARY | _O_NOINHERIT | (append ? _O_APPEND : 0));
    if (fd < 0) {
        CloseHandle(h);
        return -L_EBADF;
    }
    return fd;
}

int64_t jvm_posix_close(int32_t fd) {
    if (fd >= JVM_WIN_SOCKET_BASE) return jvm_win_socket_close(fd);
    // The VM shares the process's standard streams with the program.
    if (fd >= 0 && fd <= 2) return 0;
    return _close(fd) < 0 ? -L_EBADF : 0;
}

int64_t jvm_posix_dup(int32_t fd) {
    int copy = _dup(fd);
    return copy < 0 ? -L_EBADF : copy;
}

// Standard input with nothing to read returns -EAGAIN instead of blocking the whole VM.
static int would_block_stdin(int fd) {
    if (fd != 0) return 0;
    HANDLE h = GetStdHandle(STD_INPUT_HANDLE);
    DWORD available = 0;
    if (GetFileType(h) == FILE_TYPE_PIPE) return PeekNamedPipe(h, NULL, 0, NULL, &available, NULL) && !available;
    if (GetFileType(h) == FILE_TYPE_CHAR) return WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
    return 0;
}

int64_t jvm_posix_wait_readable(int32_t fd) {
    while (would_block_stdin(fd)) Sleep(1);
    return 0;
}

static int64_t position_of(HANDLE h, LARGE_INTEGER *at) {
    LARGE_INTEGER zero = {0};
    return ok_or_error(SetFilePointerEx(h, zero, at, FILE_CURRENT));
}

// `offset` < 0 reads at the file position. A positioned read leaves the position alone, as `pread` does.
int64_t jvm_posix_read(int32_t fd, uint8_t *buf, size_t len, int64_t offset) {
    if (fd >= JVM_WIN_SOCKET_BASE) return jvm_win_socket_read(fd, buf, len);
    if (would_block_stdin(fd)) return -L_EAGAIN;
    HANDLE_OR_FAIL(h, fd);
    DWORD want = len > 0x7ffff000 ? 0x7ffff000 : (DWORD)len, got = 0;
    LARGE_INTEGER before;
    OVERLAPPED at;
    memset(&at, 0, sizeof at);
    if (offset >= 0) {
        int64_t rc = position_of(h, &before);
        if (rc < 0) return rc;
        at.Offset = (DWORD)offset;
        at.OffsetHigh = (DWORD)((uint64_t)offset >> 32);
    }
    BOOL ok = ReadFile(h, buf, want, &got, offset >= 0 ? &at : NULL);
    DWORD error = ok ? 0 : GetLastError();
    if (offset >= 0) SetFilePointerEx(h, before, NULL, FILE_BEGIN);
    if (ok || error == ERROR_HANDLE_EOF || error == ERROR_BROKEN_PIPE) return got;
    return fail_with(error);
}

// Writes the whole buffer; `offset` < 0 writes at the file position.
int64_t jvm_posix_write(int32_t fd, const uint8_t *buf, size_t len, int64_t offset) {
    if (fd >= JVM_WIN_SOCKET_BASE) return jvm_win_socket_write(fd, buf, len);
    HANDLE_OR_FAIL(h, fd);
    LARGE_INTEGER before;
    if (offset >= 0) {
        int64_t rc = position_of(h, &before);
        if (rc < 0) return rc;
    }
    size_t done = 0;
    int64_t result = 0;
    while (done < len) {
        DWORD want = len - done > 0x7ffff000 ? 0x7ffff000 : (DWORD)(len - done), put = 0;
        OVERLAPPED at;
        memset(&at, 0, sizeof at);
        uint64_t where = (uint64_t)offset + done;
        at.Offset = (DWORD)where;
        at.OffsetHigh = (DWORD)(where >> 32);
        if (!WriteFile(h, buf + done, want, &put, offset >= 0 ? &at : NULL)) {
            result = last_error();
            break;
        }
        done += put;
    }
    if (offset >= 0) SetFilePointerEx(h, before, NULL, FILE_BEGIN);
    return result < 0 ? result : (int64_t)done;
}

// The end of `Shutdown.halt`: every thread stops and the process reports `status`.
void jvm_posix_exit(int32_t status) {
    fflush(NULL);
    _exit(status);
}

int64_t jvm_posix_seek(int32_t fd, int64_t offset, int32_t whence) {
    HANDLE_OR_FAIL(h, fd);
    LARGE_INTEGER to, at;
    to.QuadPart = offset;
    if (!SetFilePointerEx(h, to, &at, whence == 0 ? FILE_BEGIN : whence == 1 ? FILE_CURRENT : FILE_END))
        return last_error();
    return at.QuadPart;
}

static void unix_time(FILETIME t, int64_t *sec, int64_t *nsec) {
    int64_t ticks = (int64_t)(((uint64_t)t.dwHighDateTime << 32) | t.dwLowDateTime) - 116444736000000000LL;
    *sec = ticks / 10000000;
    *nsec = (ticks % 10000000) * 100;
    if (*nsec < 0) {
        *sec -= 1;
        *nsec += 1000000000;
    }
}

static int64_t stat_handle(HANDLE h, int64_t *out, size_t n) {
    int64_t v[14] = {0};
    DWORD type = GetFileType(h);
    if (type != FILE_TYPE_DISK) {
        v[0] = (type == FILE_TYPE_PIPE ? 0010000 : 0020000) | 0600;
    } else {
        BY_HANDLE_FILE_INFORMATION info;
        if (!GetFileInformationByHandle(h, &info)) return last_error();
        FILE_ATTRIBUTE_TAG_INFO tag = {0};
        GetFileInformationByHandleEx(h, FileAttributeTagInfo, &tag, sizeof tag);
        int link = (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) && tag.ReparseTag == IO_REPARSE_TAG_SYMLINK;
        int dir = (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
        int64_t write = info.dwFileAttributes & FILE_ATTRIBUTE_READONLY ? 0 : 0200;
        v[0] = link ? 0120777 : dir ? 0040555 | write : 0100444 | write;
        v[1] = (int64_t)(((uint64_t)info.nFileIndexHigh << 32) | info.nFileIndexLow);
        v[2] = info.dwVolumeSerialNumber;
        v[4] = info.nNumberOfLinks;
        v[7] = dir ? 0 : (int64_t)(((uint64_t)info.nFileSizeHigh << 32) | info.nFileSizeLow);
        unix_time(info.ftLastAccessTime, &v[8], &v[9]);
        unix_time(info.ftLastWriteTime, &v[10], &v[11]);
        unix_time(info.ftCreationTime, &v[12], &v[13]);
    }
    for (size_t i = 0; i < n && i < 14; i++) out[i] = v[i];
    return 0;
}

static HANDLE open_meta(const WCHAR *path, DWORD want, int follow) {
    DWORD flags = FILE_FLAG_BACKUP_SEMANTICS | (follow ? 0 : FILE_FLAG_OPEN_REPARSE_POINT);
    return CreateFileW(path, want, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING,
                       flags, NULL);
}

int64_t jvm_posix_stat(const uint8_t *p, size_t len, int32_t follow, int64_t *out, size_t n) {
    PATH(path, p, len);
    HANDLE h = open_meta(path, FILE_READ_ATTRIBUTES, follow);
    if (h == INVALID_HANDLE_VALUE) return last_error();
    int64_t rc = stat_handle(h, out, n);
    CloseHandle(h);
    return rc;
}

int64_t jvm_posix_fstat(int32_t fd, int64_t *out, size_t n) {
    HANDLE_OR_FAIL(h, fd);
    return stat_handle(h, out, n);
}

int64_t jvm_posix_access(const uint8_t *p, size_t len, int32_t mode) {
    PATH(path, p, len);
    DWORD attributes = GetFileAttributesW(path);
    if (attributes == INVALID_FILE_ATTRIBUTES) return last_error();
    int readonly_file = (attributes & FILE_ATTRIBUTE_READONLY) && !(attributes & FILE_ATTRIBUTE_DIRECTORY);
    return (mode & 2) && readonly_file ? -L_EACCES : 0;
}

int64_t jvm_posix_mkdir(const uint8_t *p, size_t len, int32_t mode) {
    (void)mode;
    PATH(path, p, len);
    return ok_or_error(CreateDirectoryW(path, NULL));
}

int64_t jvm_posix_rmdir(const uint8_t *p, size_t len) {
    PATH(path, p, len);
    return ok_or_error(RemoveDirectoryW(path));
}

int64_t jvm_posix_unlink(const uint8_t *p, size_t len) {
    PATH(path, p, len);
    return ok_or_error(DeleteFileW(path));
}

// File or empty directory, as `java.io.File.delete` does.
int64_t jvm_posix_remove(const uint8_t *p, size_t len) {
    PATH(path, p, len);
    DWORD attributes = GetFileAttributesW(path);
    if (attributes == INVALID_FILE_ATTRIBUTES) return last_error();
    // `File.delete` removes read-only files too.
    if (attributes & FILE_ATTRIBUTE_READONLY) SetFileAttributesW(path, attributes & ~FILE_ATTRIBUTE_READONLY);
    return ok_or_error(attributes & FILE_ATTRIBUTE_DIRECTORY ? RemoveDirectoryW(path) : DeleteFileW(path));
}

int64_t jvm_posix_rename(const uint8_t *a, size_t alen, const uint8_t *b, size_t blen) {
    PATH(from, a, alen);
    PATH(to, b, blen);
    return ok_or_error(MoveFileExW(from, to, MOVEFILE_REPLACE_EXISTING));
}

int64_t jvm_posix_link(const uint8_t *a, size_t alen, const uint8_t *b, size_t blen) {
    PATH(from, a, alen);
    PATH(to, b, blen);
    return ok_or_error(CreateHardLinkW(to, from, NULL));
}

int64_t jvm_posix_symlink(const uint8_t *a, size_t alen, const uint8_t *b, size_t blen) {
    PATH(target, a, alen);
    PATH(at, b, blen);
    DWORD attributes = GetFileAttributesW(target);
    DWORD flags = SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE;
    if (attributes != INVALID_FILE_ATTRIBUTES && (attributes & FILE_ATTRIBUTE_DIRECTORY))
        flags |= SYMBOLIC_LINK_FLAG_DIRECTORY;
    return ok_or_error(CreateSymbolicLinkW(at, target, flags));
}

int64_t jvm_posix_readlink(const uint8_t *p, size_t len, uint8_t *out, size_t cap) {
    PATH(path, p, len);
    HANDLE h = open_meta(path, FILE_READ_ATTRIBUTES, 0);
    if (h == INVALID_HANDLE_VALUE) return last_error();
    // REPARSE_DATA_BUFFER for a symlink: tag, length, reserved, then four USHORTs, flags and the names.
    uint8_t data[16 * 1024];
    DWORD got = 0;
    BOOL ok = DeviceIoControl(h, FSCTL_GET_REPARSE_POINT, NULL, 0, data, sizeof data, &got, NULL);
    CloseHandle(h);
    if (!ok || *(DWORD *)data != IO_REPARSE_TAG_SYMLINK) return -L_EINVAL;
    USHORT print_offset = *(USHORT *)(data + 12), print_length = *(USHORT *)(data + 14);
    return utf8_out((const WCHAR *)(data + 20 + print_offset), print_length / 2, out, cap);
}

int64_t jvm_posix_realpath(const uint8_t *p, size_t len, uint8_t *out, size_t cap) {
    PATH(path, p, len);
    HANDLE h = open_meta(path, FILE_READ_ATTRIBUTES, 1);
    if (h == INVALID_HANDLE_VALUE) return last_error();
    WCHAR resolved[PATH_CHARS];
    DWORD n = GetFinalPathNameByHandleW(h, resolved, PATH_CHARS, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS);
    CloseHandle(h);
    if (n == 0 || n >= PATH_CHARS) return -L_ENAMETOOLONG;
    WCHAR *start = resolved;
    if (wcsncmp(start, L"\\\\?\\UNC\\", 8) == 0) {
        start += 6;
        *start = L'\\';
    } else if (wcsncmp(start, L"\\\\?\\", 4) == 0) {
        start += 4;
    }
    return utf8_out(start, (int)(n - (start - resolved)), out, cap);
}

static int64_t set_readonly(const WCHAR *path, int32_t mode) {
    DWORD attributes = GetFileAttributesW(path);
    if (attributes == INVALID_FILE_ATTRIBUTES) return last_error();
    DWORD next = mode & 0200 ? attributes & ~FILE_ATTRIBUTE_READONLY : attributes | FILE_ATTRIBUTE_READONLY;
    return next == attributes ? 0 : ok_or_error(SetFileAttributesW(path, next));
}

// `chmod` on a path, or on `fd` when `len` is 0. Windows keeps only the write bit.
int64_t jvm_posix_chmod(const uint8_t *p, size_t len, int32_t fd, int32_t mode) {
    if (len == 0) {
        HANDLE_OR_FAIL(h, fd);
        WCHAR path[PATH_CHARS];
        DWORD n = GetFinalPathNameByHandleW(h, path, PATH_CHARS, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS);
        return n == 0 || n >= PATH_CHARS ? last_error() : set_readonly(path, mode);
    }
    PATH(path, p, len);
    return set_readonly(path, mode);
}

// NTFS has no POSIX extended attributes.
int64_t jvm_posix_xattr(int32_t fd, int32_t how, uint64_t name, uint64_t value, uint64_t size) {
    (void)fd; (void)how; (void)name; (void)value; (void)size;
    return -ENOSYS;
}

int64_t jvm_posix_chown(const uint8_t *p, size_t len, int32_t fd, int32_t uid, int32_t gid, int32_t follow) {
    (void)p, (void)len, (void)fd, (void)uid, (void)gid, (void)follow;
    return -L_ENOSYS;
}

static FILETIME file_time(int64_t ns) {
    uint64_t ticks = (uint64_t)(ns / 100 + 116444736000000000LL);
    FILETIME t = {(DWORD)ticks, (DWORD)(ticks >> 32)};
    return t;
}

// Times in nanoseconds since the epoch; a path, or `fd` when `len` is 0. INT64_MIN leaves a time alone.
int64_t jvm_posix_utimes(const uint8_t *p, size_t len, int32_t fd, int64_t atime, int64_t mtime, int32_t follow) {
    HANDLE h;
    if (len == 0) {
        h = handle_of(fd);
        if (h == INVALID_HANDLE_VALUE) return -L_EBADF;
    } else {
        PATH(path, p, len);
        h = open_meta(path, FILE_WRITE_ATTRIBUTES, follow);
        if (h == INVALID_HANDLE_VALUE) return last_error();
    }
    FILETIME a = file_time(atime == INT64_MIN ? 0 : atime), m = file_time(mtime == INT64_MIN ? 0 : mtime);
    int64_t rc = ok_or_error(SetFileTime(h, NULL, atime == INT64_MIN ? NULL : &a, mtime == INT64_MIN ? NULL : &m));
    if (len != 0) CloseHandle(h);
    return rc;
}

int64_t jvm_posix_truncate(int32_t fd, int64_t size) {
    HANDLE_OR_FAIL(h, fd);
    FILE_END_OF_FILE_INFO end;
    end.EndOfFile.QuadPart = size;
    return ok_or_error(SetFileInformationByHandle(h, FileEndOfFileInfo, &end, sizeof end));
}

int64_t jvm_posix_fsync(int32_t fd, int32_t data_only) {
    (void)data_only;
    HANDLE_OR_FAIL(h, fd);
    return ok_or_error(FlushFileBuffers(h));
}

// size INT64_MAX means "to the end of the file". A refused lock is -EAGAIN, as `fcntl` reports it.
int64_t jvm_posix_lock(int32_t fd, int32_t type, int64_t pos, int64_t size, int32_t block) {
    HANDLE_OR_FAIL(h, fd);
    OVERLAPPED at;
    memset(&at, 0, sizeof at);
    at.Offset = (DWORD)pos;
    at.OffsetHigh = (DWORD)((uint64_t)pos >> 32);
    uint64_t length = size == INT64_MAX ? (uint64_t)INT64_MAX - (uint64_t)pos : (uint64_t)size;
    DWORD low = (DWORD)length, high = (DWORD)(length >> 32);
    if (type != 0 && type != 1) return ok_or_error(UnlockFileEx(h, 0, low, high, &at));
    DWORD flags = (type == 1 ? LOCKFILE_EXCLUSIVE_LOCK : 0) | (block ? 0 : LOCKFILE_FAIL_IMMEDIATELY);
    if (LockFileEx(h, flags, 0, low, high, &at)) return 0;
    return GetLastError() == ERROR_LOCK_VIOLATION ? -L_EAGAIN : last_error();
}

int64_t jvm_posix_available(int32_t fd) {
    if (fd >= JVM_WIN_SOCKET_BASE) return jvm_win_socket_available(fd);
    HANDLE_OR_FAIL(h, fd);
    DWORD type = GetFileType(h);
    if (type == FILE_TYPE_PIPE) {
        DWORD available = 0;
        return PeekNamedPipe(h, NULL, 0, NULL, &available, NULL) ? (int64_t)available : 0;
    }
    if (type != FILE_TYPE_DISK) return 0;
    LARGE_INTEGER size, at;
    int64_t rc = position_of(h, &at);
    if (rc < 0) return rc;
    if (!GetFileSizeEx(h, &size)) return last_error();
    return size.QuadPart > at.QuadPart ? size.QuadPart - at.QuadPart : 0;
}

// A directory stream reports `.` and `..`, as `readdir` does.
typedef struct {
    HANDLE find;
    WIN32_FIND_DATAW entry;
    int pending;
} JvmDir;

uint64_t jvm_posix_opendir(const uint8_t *p, size_t len, int32_t *err) {
    WCHAR path[PATH_CHARS];
    int rc = wpath(p, len, path);
    size_t n = rc < 0 ? 0 : wcslen(path);
    if (rc < 0 || n + 3 >= PATH_CHARS) {
        *err = rc < 0 ? -rc : L_ENAMETOOLONG;
        return 0;
    }
    wcscpy(path + n, L"\\*");
    JvmDir *dir = calloc(1, sizeof *dir);
    if (!dir) {
        *err = L_ENOMEM;
        return 0;
    }
    dir->find = FindFirstFileW(path, &dir->entry);
    if (dir->find == INVALID_HANDLE_VALUE) {
        *err = (int32_t)-last_error();
        free(dir);
        return 0;
    }
    dir->pending = 1;
    *err = 0;
    return (uint64_t)(uintptr_t)dir;
}

// Name length, or 0 at the end of the stream.
int64_t jvm_posix_readdir(uint64_t handle, uint8_t *out, size_t cap) {
    JvmDir *dir = (JvmDir *)(uintptr_t)handle;
    if (!dir->pending && !FindNextFileW(dir->find, &dir->entry))
        return GetLastError() == ERROR_NO_MORE_FILES ? 0 : last_error();
    dir->pending = 0;
    return utf8_out(dir->entry.cFileName, (int)wcslen(dir->entry.cFileName), out, cap);
}

int64_t jvm_posix_closedir(uint64_t handle) {
    JvmDir *dir = (JvmDir *)(uintptr_t)handle;
    FindClose(dir->find);
    free(dir);
    return 0;
}

// Block size, total, free and available blocks.
int64_t jvm_posix_statvfs(const uint8_t *p, size_t len, int64_t *out, size_t n) {
    PATH(path, p, len);
    ULARGE_INTEGER available, total, free_bytes;
    if (!GetDiskFreeSpaceExW(path, &available, &total, &free_bytes)) return last_error();
    const int64_t block = 4096;
    int64_t v[4] = {block, (int64_t)(total.QuadPart / block), (int64_t)(free_bytes.QuadPart / block),
                    (int64_t)(available.QuadPart / block)};
    for (size_t i = 0; i < n && i < 4; i++) out[i] = v[i];
    return 0;
}

int64_t jvm_posix_strerror(int32_t err, uint8_t *out, size_t cap) {
    const char *s = err == L_ENOENT ? "No such file or directory" : err == L_EACCES ? "Permission denied"
        : err == L_EEXIST ? "File exists" : err == L_ENOTEMPTY ? "Directory not empty"
        : err == L_ENOTDIR ? "Not a directory" : err == L_EISDIR ? "Is a directory"
        : err == L_ENOSPC ? "No space left on device" : err == L_EBUSY ? "Device or resource busy"
        : err == L_EINVAL ? "Invalid argument" : err == L_ENOSYS ? "Function not implemented" : NULL;
    char numbered[32];
    if (!s) {
        snprintf(numbered, sizeof numbered, "Linux error %d", err);
        s = numbered;
    }
    size_t n = strlen(s);
    if (n > cap) n = cap;
    memcpy(out, s, n);
    return (int64_t)n;
}

// Windows has no numeric user or group ids; `which` 5 asks which standard streams are consoles.
int64_t jvm_posix_id(int32_t which) {
    if (which == 5) return (_isatty(0) ? 1 : 0) | (_isatty(1) ? 2 : 0) | (_isatty(2) ? 4 : 0);
    return -L_ENOSYS;
}

// Appends everything left in `src` to `dst`.
int64_t jvm_posix_copy(int32_t dst, int32_t src) {
    char buf[1 << 16];
    for (;;) {
        int64_t n = jvm_posix_read(src, (uint8_t *)buf, sizeof buf, -1);
        if (n <= 0) return n;
        int64_t w = jvm_posix_write(dst, (const uint8_t *)buf, (size_t)n, -1);
        if (w < 0) return w;
    }
}

// Advice only; Windows takes it at open time.
int64_t jvm_posix_fadvise(int32_t fd, int64_t offset, int64_t len, int32_t advice) {
    (void)fd, (void)offset, (void)len, (void)advice;
    return 0;
}

int64_t jvm_posix_read_at(int32_t fd, uint64_t address, uint64_t len, int64_t offset) {
    return jvm_posix_read(fd, (uint8_t *)(uintptr_t)address, (size_t)len, offset);
}

int64_t jvm_posix_write_at(int32_t fd, uint64_t address, uint64_t len, int64_t offset) {
    return jvm_posix_write(fd, (const uint8_t *)(uintptr_t)address, (size_t)len, offset);
}

static uint64_t granularity(void) {
    SYSTEM_INFO info;
    GetSystemInfo(&info);
    return info.dwAllocationGranularity;
}

// `FileChannelImpl.MAP_RO` 0, `MAP_RW` 1, `MAP_PV` 2. A view starts on a 64 KiB boundary, so the address
// returned may sit inside it; `munmap` finds the view's base again. `want`: the view's address, 0 for any.
int64_t jvm_posix_mmap(uint64_t want, int32_t fd, int32_t mode, int64_t pos, uint64_t len) {
    HANDLE_OR_FAIL(h, fd);
    uint64_t skip = (uint64_t)pos % granularity(), from = (uint64_t)pos - skip, end = (uint64_t)pos + len;
    HANDLE mapping = CreateFileMappingW(h, NULL, mode == 0 ? PAGE_READONLY : mode == 1 ? PAGE_READWRITE : PAGE_WRITECOPY,
                                        (DWORD)(end >> 32), (DWORD)end, NULL);
    if (!mapping) return last_error();
    DWORD access = mode == 0 ? FILE_MAP_READ : mode == 1 ? FILE_MAP_WRITE : FILE_MAP_COPY;
    uint8_t *view = MapViewOfFileEx(mapping, access, (DWORD)(from >> 32), (DWORD)from, (SIZE_T)(len + skip), (void *)(uintptr_t)want);
    int64_t rc = view ? (int64_t)(uintptr_t)(view + skip) : last_error();
    CloseHandle(mapping);
    return rc;
}

int64_t jvm_posix_munmap(uint64_t address, uint64_t len) {
    (void)len;
    MEMORY_BASIC_INFORMATION info;
    if (!VirtualQuery((void *)(uintptr_t)address, &info, sizeof info)) return last_error();
    return ok_or_error(UnmapViewOfFile(info.AllocationBase));
}

int64_t jvm_posix_msync(uint64_t address, uint64_t len) {
    return ok_or_error(FlushViewOfFile((void *)(uintptr_t)address, (SIZE_T)len));
}

// ── Native stack room ───────────────────────────────────────────────────────
// The interpreter recurses once per Java frame. Windows fixes the reserve when the program is linked
// (a directive in the object file: a package may not pass linker flags).
#pragma comment(linker, "/STACK:117440512")

#define JVM_STACK_MARGIN ((uintptr_t)1 << 20)

static __declspec(thread) uintptr_t jvm_stack_low, jvm_stack_top;

// 0: room for another Java frame; 1: the thread's stack is nearly used up;
// 2: running on a stack that is not the thread's own (an AOT fiber).
int32_t jvm_posix_stack_room(void) {
    char here;
    uintptr_t at = (uintptr_t)&here;
    if (jvm_stack_top == 0) {
        ULONG_PTR low, top;
        GetCurrentThreadStackLimits(&low, &top);
        jvm_stack_low = low;
        jvm_stack_top = top;
    }
    if (at >= jvm_stack_top || at < jvm_stack_low) return 2;
    return at < jvm_stack_low + JVM_STACK_MARGIN ? 1 : 0;
}

// Processes and the management beans (`process_bridge.c`) are Linux-only.
static int64_t filetime_ns(FILETIME t) {
    return (int64_t)((((uint64_t)t.dwHighDateTime << 32) | t.dwLowDateTime) * 100);
}

// `out`: parent pid (unknown: -1), start time (ms since 1970), CPU time (ns).
int64_t jvm_posix_proc_stat(int64_t pid, int64_t *out, size_t len) {
    if (len < 3) return -L_EINVAL;
    HANDLE h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, (DWORD)pid);
    if (!h) return last_error();
    FILETIME created, exited, kernel, user;
    BOOL ok = GetProcessTimes(h, &created, &exited, &kernel, &user);
    CloseHandle(h);
    if (!ok) return last_error();
    out[0] = -1;
    out[1] = filetime_ns(created) / 1000000 - 11644473600000LL;
    out[2] = filetime_ns(kernel) + filetime_ns(user);
    return 0;
}
int64_t jvm_posix_proc_pids(int64_t parent, int64_t *pids, size_t n, int64_t *ppids, size_t np, int64_t *starts, size_t ns) { (void)parent; (void)pids; (void)n; (void)ppids; (void)np; (void)starts; (void)ns; return -L_ENOSYS; }
int64_t jvm_posix_proc_info(int64_t pid, int32_t what, uint8_t *out, size_t cap) { (void)pid; (void)what; (void)out; (void)cap; return -L_ENOSYS; }
int64_t jvm_posix_proc_kill(int64_t pid, int32_t force) { (void)pid; (void)force; return -L_ENOSYS; }
int64_t jvm_posix_proc_pidfd(int64_t pid) { (void)pid; return -L_ENOSYS; }
int64_t jvm_posix_proc_wait(int64_t pid, int32_t reap) { (void)pid; (void)reap; return -L_ENOSYS; }
int64_t jvm_posix_proc_spawn(const uint8_t *prog, size_t prog_len, const uint8_t *args, size_t args_len, int32_t argc, const uint8_t *env, size_t env_len, int32_t envc, const uint8_t *dir, size_t dir_len, int32_t *fds, size_t nfds, int32_t merge) { (void)prog; (void)prog_len; (void)args; (void)args_len; (void)argc; (void)env; (void)env_len; (void)envc; (void)dir; (void)dir_len; (void)fds; (void)nfds; (void)merge; return -L_ENOSYS; }
int64_t jvm_posix_environ(uint8_t *out, size_t cap) { (void)out; (void)cap; return -L_ENOSYS; }
int64_t jvm_posix_is_pipe(int32_t fd) { (void)fd; return 0; }
// The questions of `process_bridge.c` that the Windows JDK leaves to the VM.
int64_t jvm_posix_system(int32_t what) {
    SYSTEM_INFO cpu;
    MEMORYSTATUSEX memory = {.dwLength = sizeof memory};
    PROCESS_MEMORY_COUNTERS used = {.cb = sizeof used};
    int64_t times[3];
    GetSystemInfo(&cpu);
    if (!GlobalMemoryStatusEx(&memory) || !K32GetProcessMemoryInfo(GetCurrentProcess(), &used, sizeof used)) return last_error();
    switch (what) {
        case 0: return GetCurrentProcessId();
        case 1: case 11: case 12: return cpu.dwNumberOfProcessors;
        case 2: return (int64_t)memory.ullTotalPhys;
        case 3: return (int64_t)memory.ullAvailPhys;
        case 4: return (int64_t)(memory.ullTotalPageFile - memory.ullTotalPhys);
        case 5: return (int64_t)(memory.ullAvailPageFile > memory.ullAvailPhys ? memory.ullAvailPageFile - memory.ullAvailPhys : 0);
        case 6: return jvm_posix_proc_stat(GetCurrentProcessId(), times, 3) ? -L_EINVAL : times[2];
        case 9: return (int64_t)used.PagefileUsage;
        case 10: return (int64_t)used.WorkingSetSize;
        default: return -L_ENOSYS;
    }
}
// A window on a hidden desktop takes no Ctrl+Break, so `BLOOD_JVM_DUMP_EVERY=<seconds>` asks for the dump instead.
int64_t jvm_posix_dump_wanted(void) {
    static ULONGLONG every, next;
    static int read;
    if (!read) {
        read = 1;
        const char *text = getenv("BLOOD_JVM_DUMP_EVERY");
        every = text ? 1000ULL * strtoull(text, NULL, 10) : 0;
        next = GetTickCount64() + every;
    }
    if (every == 0 || GetTickCount64() < next) return 0;
    next = GetTickCount64() + every;
    return 1;
}
int64_t jvm_posix_dump_line(const uint8_t *text, size_t len) { return fprintf(stderr, "%.*s\n", (int)len, (const char *)text); }

// File watching is Linux's (`posix_bridge.c`); the Windows JDK has its own service.
int64_t jvm_posix_inotify_init(void) { return -ENOSYS; }
int64_t jvm_posix_inotify_add(int32_t fd, uint64_t path, int32_t mask) { return -ENOSYS; }
int64_t jvm_posix_inotify_rm(int32_t fd, int32_t wd) { return -ENOSYS; }
int64_t jvm_posix_either(int32_t a, int32_t b) { return -ENOSYS; }
int64_t jvm_posix_blocking(int32_t fd, int32_t blocking) { return -ENOSYS; }
int64_t jvm_posix_socketpair(void) { return -ENOSYS; }

/* Windows has no copy of a running process: a start is kept by the process that made it. */
int32_t jvm_posix_copy_process(void) { return -1; }
void jvm_posix_huge_heap(void) {}
void jvm_posix_leave(int32_t code) { ExitProcess((UINT)code); }
