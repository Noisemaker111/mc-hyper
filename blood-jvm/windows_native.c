// The natives only the Windows JDK declares (`sun.nio.fs.WindowsNativeDispatcher`, the `java.io.WinNTFileSystem`
// calls with no POSIX twin, process, environment and seed lookups) on Win32 itself. One entry point,
// `jvm_win_call`: `op` picks the call, `args` are its integers and native addresses, `in` is a Java string as
// UTF-8 and `out` receives anything that is not one integer. A result >= 0 succeeded; otherwise it is
// `-GetLastError()`, which Java sees as `WindowsException.lastError`.
//
// File handles are the VM's own descriptors (`windows_files.c`), so `FileDispatcherImpl` reads what
// `CreateFile` opened. Every other HANDLE carries `HANDLE_TAG`.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <aclapi.h>
#include <bcrypt.h>
#include <iphlpapi.h>
#include <direct.h>
#include <fcntl.h>
#include <io.h>
#include <stdio.h>
#include <sddl.h>
#include <winioctl.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

#pragma comment(lib, "advapi32")
#pragma comment(lib, "user32")
#pragma comment(lib, "bcrypt")

#define HANDLE_TAG (1LL << 62)
#define HANDLE_BITS 0xffffffffffffLL
#define PATH_CHARS 4096

static int64_t tag(HANDLE h) { return HANDLE_TAG | ((int64_t)(intptr_t)h & HANDLE_BITS); }

static HANDLE untag(int64_t v) {
    int64_t raw = v & HANDLE_BITS;
    if (raw & (1LL << 47)) raw |= ~HANDLE_BITS;
    return (HANDLE)(intptr_t)raw;
}

// A tagged handle, or the OS handle behind one of the VM's file descriptors.
static HANDLE any_handle(int64_t v) {
    if (v == -1) return INVALID_HANDLE_VALUE;
    return v & HANDLE_TAG ? untag(v) : (HANDLE)_get_osfhandle((int)v);
}

static int64_t last(void) { return -(int64_t)GetLastError(); }
static int64_t done(BOOL ok) { return ok ? 0 : last(); }

static int64_t text(const WCHAR *s, int chars, uint8_t *out, size_t cap) {
    if (chars == 0) return 0;
    int n = WideCharToMultiByte(CP_UTF8, 0, s, chars, (char *)out, (int)cap, NULL, NULL);
    return n > 0 ? n : -(int64_t)ERROR_INSUFFICIENT_BUFFER;
}

static int wide(const uint8_t *s, size_t len, WCHAR *out) {
    int n = len ? MultiByteToWideChar(CP_UTF8, 0, (const char *)s, (int)len, out, PATH_CHARS - 1) : 0;
    if (len && n <= 0) return 0;
    out[n] = 0;
    return 1;
}

static void put64(uint8_t *out, size_t at, int64_t v) { memcpy(out + at * 8, &v, 8); }

// `java.io.File.getCanonicalPath`: absolute, `.` and `..` resolved, and every component that exists spelled
// as the disk spells it. Components from the first missing one on stay as written.
static int64_t canonical(const WCHAR *path, uint8_t *out, size_t cap) {
    static WCHAR full[PATH_CHARS], built[PATH_CHARS], probe[PATH_CHARS];
    DWORD n = GetFullPathNameW(path, PATH_CHARS, full, NULL);
    if (n == 0 || n >= PATH_CHARS) return n ? -(int64_t)ERROR_BUFFER_OVERFLOW : last();
    size_t root = 0;
    if (n >= 3 && full[1] == L':') {
        full[0] = (WCHAR)(ULONG_PTR)CharUpperW((LPWSTR)(ULONG_PTR)full[0]);
        root = 3;
    } else if (n >= 2 && full[0] == L'\\' && full[1] == L'\\') {
        WCHAR *share = wcschr(full + 2, L'\\');
        WCHAR *rest = share ? wcschr(share + 1, L'\\') : NULL;
        root = rest ? (size_t)(rest - full) + 1 : n;
    }
    memcpy(built, full, root * sizeof(WCHAR));
    size_t used = root;
    int exists = 1;
    for (WCHAR *part = full + root; *part;) {
        WCHAR *end = wcschr(part, L'\\');
        size_t len = end ? (size_t)(end - part) : wcslen(part);
        const WCHAR *name = part;
        size_t name_len = len;
        WIN32_FIND_DATAW found;
        if (exists && len && used + len < PATH_CHARS && !wmemchr(part, L'*', len) && !wmemchr(part, L'?', len)) {
            memcpy(probe, built, used * sizeof(WCHAR));
            memcpy(probe + used, part, len * sizeof(WCHAR));
            probe[used + len] = 0;
            HANDLE h = FindFirstFileW(probe, &found);
            if (h == INVALID_HANDLE_VALUE) exists = 0;
            else {
                FindClose(h);
                name = found.cFileName;
                name_len = wcslen(found.cFileName);
            }
        }
        if (used + name_len + 1 >= PATH_CHARS) return -(int64_t)ERROR_BUFFER_OVERFLOW;
        memcpy(built + used, name, name_len * sizeof(WCHAR));
        used += name_len;
        if (!end) break;
        built[used++] = L'\\';
        part = end + 1;
    }
    return text(built, (int)used, out, cap);
}

static int64_t create_file(const WCHAR *name, DWORD access, DWORD share, SECURITY_DESCRIPTOR *sd, DWORD how,
                           DWORD flags) {
    SECURITY_ATTRIBUTES sa = {sizeof sa, sd, FALSE};
    HANDLE h = CreateFileW(name, access, share, sd ? &sa : NULL, how, flags, NULL);
    if (h == INVALID_HANDLE_VALUE) return last();
    int fd = _open_osfhandle((intptr_t)h, _O_BINARY | _O_NOINHERIT);
    if (fd < 0) {
        CloseHandle(h);
        return -(int64_t)ERROR_TOO_MANY_OPEN_FILES;
    }
    return fd;
}

// The strings of `LookupAccountSid`: use, then `domain\0name`.
static int64_t account_of(PSID sid, uint8_t *out, size_t cap) {
    WCHAR name[256], domain[256];
    DWORD name_len = 256, domain_len = 256;
    SID_NAME_USE use;
    if (!LookupAccountSidW(NULL, sid, name, &name_len, domain, &domain_len, &use)) return last();
    put64(out, 0, use);
    int64_t d = text(domain, (int)domain_len, out + 8, cap - 9);
    if (d < 0) return d;
    out[8 + d] = 0;
    int64_t m = text(name, (int)name_len, out + 9 + d, cap - 9 - (size_t)d);
    return m < 0 ? m : 9 + d + m;
}

int64_t jvm_win_call(int32_t op, const int64_t *a, size_t na, const uint8_t *in, size_t in_len, uint8_t *out,
                     size_t cap) {
    int64_t v[8] = {0};
    for (size_t i = 0; i < na && i < 8; i++) v[i] = a[i];
#define AT(i) ((void *)(uintptr_t)v[i])
#define W(i) ((const WCHAR *)(uintptr_t)v[i])
    switch (op) {
        case 1: return create_file(W(0), (DWORD)v[1], (DWORD)v[2], AT(3), (DWORD)v[4], (DWORD)v[5]);
        case 2:  // CloseHandle
            if (v[0] & HANDLE_TAG) return done(CloseHandle(untag(v[0])));
            return v[0] > 2 && _close((int)v[0]) != 0 ? -(int64_t)ERROR_INVALID_HANDLE : 0;
        case 3: return done(DeleteFileW(W(0)));
        case 4: {
            SECURITY_ATTRIBUTES sa = {sizeof sa, AT(1), FALSE};
            return done(CreateDirectoryW(W(0), v[1] ? &sa : NULL));
        }
        case 5: return done(RemoveDirectoryW(W(0)));
        case 6: {
            LARGE_INTEGER size;
            return GetFileSizeEx(any_handle(v[0]), &size) ? size.QuadPart : last();
        }
        case 7: {  // FindFirstFile0: handle, attributes, name
            WIN32_FIND_DATAW data;
            HANDLE h = FindFirstFileW(W(0), &data);
            if (h == INVALID_HANDLE_VALUE) return last();
            put64(out, 0, tag(h));
            put64(out, 1, data.dwFileAttributes);
            int64_t n = text(data.cFileName, (int)wcslen(data.cFileName), out + 16, cap - 16);
            return n < 0 ? n : 16 + n;
        }
        case 8: {  // FindFirstFile1 into a WIN32_FIND_DATAW
            HANDLE h = FindFirstFileW(W(0), AT(1));
            return h == INVALID_HANDLE_VALUE ? last() : tag(h);
        }
        case 9: {  // FindNextFile0: the name's length, 0 at the end
            WIN32_FIND_DATAW *data = AT(1);
            if (!FindNextFileW(untag(v[0]), data)) return GetLastError() == ERROR_NO_MORE_FILES ? 0 : last();
            return text(data->cFileName, (int)wcslen(data->cFileName), out, cap);
        }
        case 10: {  // FindFirstStream0: handle (-1 when the file has none), name
            WIN32_FIND_STREAM_DATA data;
            HANDLE h = FindFirstStreamW(W(0), FindStreamInfoStandard, &data, 0);
            if (h == INVALID_HANDLE_VALUE) {
                if (GetLastError() != ERROR_HANDLE_EOF) return last();
                put64(out, 0, -1);
                return 8;
            }
            put64(out, 0, tag(h));
            int64_t n = text(data.cStreamName, (int)wcslen(data.cStreamName), out + 8, cap - 8);
            return n < 0 ? n : 8 + n;
        }
        case 11: {
            WIN32_FIND_STREAM_DATA data;
            if (!FindNextStreamW(untag(v[0]), &data)) return GetLastError() == ERROR_HANDLE_EOF ? 0 : last();
            return text(data.cStreamName, (int)wcslen(data.cStreamName), out, cap);
        }
        case 12: return done(FindClose(untag(v[0])));
        case 13: return done(GetFileInformationByHandle(any_handle(v[0]), AT(1)));
        case 14: return done(CopyFileExW(W(0), W(1), NULL, NULL, AT(3), (DWORD)v[2]));
        case 15: return done(MoveFileExW(W(0), W(1), (DWORD)v[2]));
        case 16: {
            DWORD attributes = GetFileAttributesW(W(0));
            return attributes == INVALID_FILE_ATTRIBUTES ? last() : (int64_t)attributes;
        }
        case 17: return done(SetFileAttributesW(W(0), (DWORD)v[1]));
        case 18: return done(GetFileAttributesExW(W(0), GetFileExInfoStandard, AT(1)));
        case 19: {  // SetFileTime0: -1 leaves a time alone
            FILETIME t[3];
            FILETIME *p[3];
            for (int i = 0; i < 3; i++) {
                t[i].dwLowDateTime = (DWORD)v[i + 1];
                t[i].dwHighDateTime = (DWORD)((uint64_t)v[i + 1] >> 32);
                p[i] = v[i + 1] == -1 ? NULL : &t[i];
            }
            return done(SetFileTime(any_handle(v[0]), p[0], p[1], p[2]));
        }
        case 20: return done(SetEndOfFile(any_handle(v[0])));
        case 21: return GetLogicalDrives();
        case 22: {  // GetVolumeInformation0: serial, flags, `file system\0volume`
            WCHAR volume[MAX_PATH + 1], system[MAX_PATH + 1];
            DWORD serial, component, flags;
            if (!GetVolumeInformationW(W(0), volume, MAX_PATH + 1, &serial, &component, &flags, system, MAX_PATH + 1))
                return last();
            put64(out, 0, (int32_t)serial);
            put64(out, 1, (int32_t)flags);
            int64_t s = text(system, (int)wcslen(system), out + 16, cap - 17);
            if (s < 0) return s;
            out[16 + s] = 0;
            int64_t n = text(volume, (int)wcslen(volume), out + 17 + s, cap - 17 - (size_t)s);
            return n < 0 ? n : 17 + s + n;
        }
        case 23: return GetDriveTypeW(W(0));
        case 24: {
            ULARGE_INTEGER available, total, unused;
            if (!GetDiskFreeSpaceExW(W(0), &available, &total, &unused)) return last();
            put64(out, 0, (int64_t)available.QuadPart);
            put64(out, 1, (int64_t)total.QuadPart);
            put64(out, 2, (int64_t)unused.QuadPart);
            return 24;
        }
        case 25: {
            DWORD sectors, bytes, free_clusters, clusters;
            return GetDiskFreeSpaceW(W(0), &sectors, &bytes, &free_clusters, &clusters) ? (int64_t)bytes : last();
        }
        case 26: {
            WCHAR root[PATH_CHARS];
            if (!GetVolumePathNameW(W(0), root, PATH_CHARS)) return last();
            return text(root, (int)wcslen(root), out, cap);
        }
        case 27: return done(CreateHardLinkW(W(0), W(1), NULL));
        case 28: return done(CreateSymbolicLinkW(W(0), W(1), (DWORD)v[2]));
        case 29: {
            static WCHAR full[PATH_CHARS * 8];
            DWORD n = GetFullPathNameW(W(0), PATH_CHARS * 8, full, NULL);
            return n == 0 ? last() : text(full, (int)n, out, cap);
        }
        case 30: {
            static WCHAR resolved[PATH_CHARS * 8];
            DWORD n = GetFinalPathNameByHandleW(any_handle(v[0]), resolved, PATH_CHARS * 8, 0);
            return n == 0 ? last() : text(resolved, (int)n, out, cap);
        }
        case 31: {  // FormatMessage, without its trailing newline
            WCHAR message[512];
            DWORD n = FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, NULL, (DWORD)v[0], 0,
                                     message, 512, NULL);
            while (n && (message[n - 1] == L'\n' || message[n - 1] == L'\r' || message[n - 1] == L' ')) n--;
            return text(message, (int)n, out, cap);
        }
        case 32: LocalFree(AT(0)); return 0;
        case 33: {
            DWORD got;
            return done(DeviceIoControl(any_handle(v[0]), FSCTL_GET_REPARSE_POINT, NULL, 0, AT(1), (DWORD)v[2], &got,
                                        NULL));
        }
        case 34: {
            DWORD got;
            return done(DeviceIoControl(any_handle(v[0]), FSCTL_SET_SPARSE, NULL, 0, NULL, 0, &got, NULL));
        }
        // ── Security ────────────────────────────────────────────────────
        case 35: return done(InitializeSecurityDescriptor(AT(0), SECURITY_DESCRIPTOR_REVISION));
        case 36: return done(InitializeAcl(AT(0), (DWORD)v[1], ACL_REVISION));
        case 37: {  // GetFileSecurity0: the length needed
            DWORD needed = 0;
            if (!GetFileSecurityW(W(0), (DWORD)v[1], AT(2), (DWORD)v[3], &needed) &&
                GetLastError() != ERROR_INSUFFICIENT_BUFFER)
                return last();
            return needed;
        }
        case 38: return done(SetFileSecurityW(W(0), (DWORD)v[1], AT(2)));
        case 39: {
            PSID owner;
            BOOL defaulted;
            return GetSecurityDescriptorOwner(AT(0), &owner, &defaulted) ? (int64_t)(intptr_t)owner : last();
        }
        case 40: return done(SetSecurityDescriptorOwner(AT(0), AT(1), FALSE));
        case 41: {
            BOOL present, defaulted;
            PACL acl = NULL;
            if (!GetSecurityDescriptorDacl(AT(0), &present, &acl, &defaulted)) return last();
            return present ? (int64_t)(intptr_t)acl : 0;
        }
        case 42: return done(SetSecurityDescriptorDacl(AT(0), TRUE, AT(1), FALSE));
        case 43: {
            ACL_SIZE_INFORMATION size;
            return GetAclInformation(AT(0), &size, sizeof size, AclSizeInformation) ? (int64_t)size.AceCount : last();
        }
        case 44: {
            void *ace;
            return GetAce(AT(0), (DWORD)v[1], &ace) ? (int64_t)(intptr_t)ace : last();
        }
        case 45: return done(AddAccessAllowedAceEx(AT(0), ACL_REVISION, (DWORD)v[1], (DWORD)v[2], AT(3)));
        case 46: return done(AddAccessDeniedAceEx(AT(0), ACL_REVISION, (DWORD)v[1], (DWORD)v[2], AT(3)));
        case 47: return account_of(AT(0), out, cap);
        case 48: {  // LookupAccountName0: the SID's size
            WCHAR domain[256];
            DWORD sid_len = (DWORD)v[2], domain_len = 256;
            SID_NAME_USE use;
            if (!LookupAccountNameW(NULL, W(0), AT(1), &sid_len, domain, &domain_len, &use) &&
                GetLastError() != ERROR_INSUFFICIENT_BUFFER)
                return last();
            return sid_len;
        }
        case 49: return GetLengthSid(AT(0));
        case 50: {
            WCHAR *string;
            if (!ConvertSidToStringSidW(AT(0), &string)) return last();
            int64_t n = text(string, (int)wcslen(string), out, cap);
            LocalFree(string);
            return n;
        }
        case 51: {
            PSID sid;
            return ConvertStringSidToSidW(W(0), &sid) ? (int64_t)(intptr_t)sid : last();
        }
        case 52: return tag(GetCurrentProcess());
        case 53: return tag(GetCurrentThread());
        case 54: {
            HANDLE token;
            return OpenProcessToken(untag(v[0]), (DWORD)v[1], &token) ? tag(token) : last();
        }
        case 55: {  // OpenThreadToken: 0 when the thread does not impersonate
            HANDLE token;
            if (!OpenThreadToken(untag(v[0]), (DWORD)v[1], (BOOL)v[2], &token))
                return GetLastError() == ERROR_NO_TOKEN ? 0 : last();
            return tag(token);
        }
        case 56: {
            HANDLE copy;
            return DuplicateTokenEx(untag(v[0]), (DWORD)v[1], NULL, SecurityImpersonation, TokenImpersonation, &copy)
                       ? tag(copy) : last();
        }
        case 57: {
            HANDLE thread = untag(v[0]);
            return done(SetThreadToken(v[0] ? &thread : NULL, v[1] ? untag(v[1]) : NULL));
        }
        case 58: {
            DWORD needed = 0;
            if (!GetTokenInformation(untag(v[0]), (TOKEN_INFORMATION_CLASS)v[1], AT(2), (DWORD)v[3], &needed) &&
                GetLastError() != ERROR_INSUFFICIENT_BUFFER)
                return last();
            return needed;
        }
        case 59: {
            TOKEN_PRIVILEGES privileges;
            privileges.PrivilegeCount = 1;
            memcpy(&privileges.Privileges[0].Luid, &v[1], sizeof(LUID));
            privileges.Privileges[0].Attributes = (DWORD)v[2];
            return done(AdjustTokenPrivileges(untag(v[0]), FALSE, &privileges, 0, NULL, NULL));
        }
        case 60: {  // AccessCheck
            GENERIC_MAPPING mapping = {(DWORD)v[3], (DWORD)v[4], (DWORD)v[5], (DWORD)v[6]};
            DWORD mask = (DWORD)v[2], granted = 0, set_len = sizeof(PRIVILEGE_SET);
            PRIVILEGE_SET set = {0};
            BOOL result = FALSE;
            MapGenericMask(&mask, &mapping);
            if (!AccessCheck(AT(1), untag(v[0]), mask, &mapping, &set, &set_len, &granted, &result)) return last();
            return result ? 1 : 0;
        }
        case 61: {
            LUID luid;
            if (!LookupPrivilegeValueW(NULL, W(0), &luid)) return last();
            int64_t bits;
            memcpy(&bits, &luid, sizeof bits);
            return bits;
        }
        // ── `WinNTFileSystem`, process and environment ──────────────────
        case 70: {
            WCHAR path[PATH_CHARS];
            if (!wide(in, in_len, path)) return -(int64_t)ERROR_BUFFER_OVERFLOW;
            return canonical(path, out, cap);
        }
        case 79: {  // getFinalPath0
            WCHAR path[PATH_CHARS], final[PATH_CHARS];
            if (!wide(in, in_len, path)) return -(int64_t)ERROR_BUFFER_OVERFLOW;
            HANDLE file = CreateFileW(path, 0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL,
                                      OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
            if (file == INVALID_HANDLE_VALUE) return last();
            DWORD chars = GetFinalPathNameByHandleW(file, final, PATH_CHARS, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS);
            int64_t failed = chars == 0 || chars >= PATH_CHARS ? last() : 0;
            CloseHandle(file);
            if (failed) return failed;
            // `\\?\C:\x` is `C:\x`, and `\\?\UNC\host\x` is `\\host\x`.
            const WCHAR *from = final;
            if (!wcsncmp(final, L"\\\\?\\UNC\\", 8)) {
                final[6] = L'\\';
                from = final + 6;
                chars -= 6;
            } else if (!wcsncmp(final, L"\\\\?\\", 4)) {
                from = final + 4;
                chars -= 4;
            }
            return text(from, (int)chars, out, cap);
        }
        case 71: {  // getDriveDirectory: without the `X:`
            WCHAR directory[PATH_CHARS];
            if (!(GetLogicalDrives() & (1u << (v[0] - 1))) || !_wgetdcwd((int)v[0], directory, PATH_CHARS)) return 0;
            return text(directory + 2, (int)wcslen(directory + 2), out, cap);
        }
        case 72: return SetErrorMode((UINT)v[0]);
        case 73: {  // The environment block, NULs included
            WCHAR *block = GetEnvironmentStringsW();
            if (!block) return last();
            size_t chars = 0;
            while (block[chars] || block[chars + 1]) chars++;
            int64_t n = text(block, (int)chars + 2, out, cap);
            FreeEnvironmentStringsW(block);
            return n;
        }
        case 74: return GetCurrentProcessId();
        case 75: {  // isAlive0: start time in ms, -1 when there is no such process (not an error)
            HANDLE h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, (DWORD)v[0]);
            int64_t start = -1;
            DWORD status;
            FILETIME created, exited, kernel, user;
            if (h && GetExitCodeProcess(h, &status) && status == STILL_ACTIVE &&
                GetProcessTimes(h, &created, &exited, &kernel, &user)) {
                uint64_t ticks = ((uint64_t)created.dwHighDateTime << 32) | created.dwLowDateTime;
                start = (int64_t)(ticks / 10000) - 11644473600000LL;
            }
            if (h) CloseHandle(h);
            put64(out, 0, start);
            return 8;
        }
        case 76:
            return BCryptGenRandom(NULL, out, (ULONG)cap, BCRYPT_USE_SYSTEM_PREFERRED_RNG) == 0
                       ? (int64_t)cap : -(int64_t)ERROR_GEN_FAILURE;
        case 77: {  // The registry string `value` under `HKEY_CLASSES_ROOT\key`
            WCHAR data[1024];
            DWORD bytes = sizeof data;
            LSTATUS rc = RegGetValueW(HKEY_CLASSES_ROOT, W(0), W(1), RRF_RT_REG_SZ, NULL, data, &bytes);
            return rc ? -(int64_t)rc : text(data, (int)wcslen(data), out, cap);
        }
        case 78: {  // The DNS search suffix, a newline, then the DNS servers, space-separated.
            static union { FIXED_INFO info; unsigned char room[16384]; } net;
            ULONG size = sizeof net;
            DWORD rc = GetNetworkParams(&net.info, &size);
            if (rc != ERROR_SUCCESS) return -(int64_t)rc;
            int n = snprintf((char *)out, cap, "%s\n", net.info.DomainName);
            if (n < 0 || (size_t)n >= cap) return -(int64_t)ERROR_INSUFFICIENT_BUFFER;
            for (IP_ADDR_STRING *server = &net.info.DnsServerList; server; server = server->Next) {
                int more = snprintf((char *)out + n, cap - n, "%s ", server->IpAddress.String);
                if (more < 0 || (size_t)(n + more) >= cap) break;
                n += more;
            }
            return n;
        }
        default: return -(int64_t)ERROR_CALL_NOT_IMPLEMENTED;
    }
}
