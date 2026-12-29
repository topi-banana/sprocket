#define _GNU_SOURCE

/*
 * The shim defines libc functions such as pread itself. Fortified glibc
 * headers emit always_inline wrappers for the same functions, which fail to
 * compile when the wrappers resolve to the shim's definitions. Run with
 * fortification disabled so the headers provide plain declarations.
 */
#undef _FORTIFY_SOURCE
#define _FORTIFY_SOURCE 0

#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <sys/uio.h>
#include <unistd.h>

/*
 * Small LD_PRELOAD shim used by the performance benchmark.
 *
 * It counts allocator calls/bytes and bytes read/written through libc for the
 * measured process and writes a key=value summary on exit. Keeping this out of
 * the compilers themselves means both OpenJDK javac and sprocket-javac are
 * measured at the same process boundary.
 */

extern void *__libc_malloc(size_t size);
extern void *__libc_calloc(size_t count, size_t size);
extern void *__libc_realloc(void *pointer, size_t size);
extern void __libc_free(void *pointer);
extern void *__libc_memalign(size_t alignment, size_t size);

static volatile int shim_enabled = 1;
static unsigned long long allocation_calls;
static unsigned long long allocation_bytes;
static unsigned long long deallocation_calls;
static unsigned long long reallocation_calls;
static unsigned long long read_calls;
static unsigned long long read_bytes;
static unsigned long long write_calls;
static unsigned long long write_bytes;

static int counting(void) {
    return __atomic_load_n(&shim_enabled, __ATOMIC_RELAXED) != 0;
}

static void record_allocation(size_t size) {
    if (!counting()) {
        return;
    }
    __atomic_fetch_add(&allocation_calls, 1ULL, __ATOMIC_RELAXED);
    __atomic_fetch_add(&allocation_bytes, (unsigned long long)size, __ATOMIC_RELAXED);
}

static void record_reallocation(size_t size) {
    if (!counting()) {
        return;
    }
    __atomic_fetch_add(&reallocation_calls, 1ULL, __ATOMIC_RELAXED);
    __atomic_fetch_add(&allocation_calls, 1ULL, __ATOMIC_RELAXED);
    __atomic_fetch_add(&allocation_bytes, (unsigned long long)size, __ATOMIC_RELAXED);
}

void *malloc(size_t size) {
    void *pointer = __libc_malloc(size);
    if (pointer != NULL) {
        record_allocation(size);
    }
    return pointer;
}

void *calloc(size_t count, size_t size) {
    void *pointer = __libc_calloc(count, size);
    if (pointer != NULL) {
        if (count != 0 && size > UINT64_MAX / count) {
            record_allocation(SIZE_MAX);
        } else {
            record_allocation(count * size);
        }
    }
    return pointer;
}

void *realloc(void *pointer, size_t size) {
    void *result = __libc_realloc(pointer, size);
    if (result != NULL) {
        record_reallocation(size);
    }
    return result;
}

void free(void *pointer) {
    if (pointer != NULL) {
        if (counting()) {
            __atomic_fetch_add(&deallocation_calls, 1ULL, __ATOMIC_RELAXED);
        }
        __libc_free(pointer);
    }
}

void *memalign(size_t alignment, size_t size) {
    void *pointer = __libc_memalign(alignment, size);
    if (pointer != NULL) {
        record_allocation(size);
    }
    return pointer;
}

void *aligned_alloc(size_t alignment, size_t size) {
    return memalign(alignment, size);
}

int posix_memalign(void **output, size_t alignment, size_t size) {
    if (alignment < sizeof(void *) || (alignment & (alignment - 1)) != 0) {
        return 22;
    }
    void *pointer = __libc_memalign(alignment, size);
    if (pointer == NULL) {
        return 12;
    }
    record_allocation(size);
    *output = pointer;
    return 0;
}

static void record_read(ssize_t result) {
    if (result > 0 && counting()) {
        __atomic_fetch_add(&read_calls, 1ULL, __ATOMIC_RELAXED);
        __atomic_fetch_add(&read_bytes, (unsigned long long)result, __ATOMIC_RELAXED);
    } else if (result == 0 && counting()) {
        __atomic_fetch_add(&read_calls, 1ULL, __ATOMIC_RELAXED);
    }
}

static void record_write(ssize_t result) {
    if (result > 0 && counting()) {
        __atomic_fetch_add(&write_calls, 1ULL, __ATOMIC_RELAXED);
        __atomic_fetch_add(&write_bytes, (unsigned long long)result, __ATOMIC_RELAXED);
    } else if (result == 0 && counting()) {
        __atomic_fetch_add(&write_calls, 1ULL, __ATOMIC_RELAXED);
    }
}

ssize_t read(int descriptor, void *buffer, size_t count) {
    ssize_t result = syscall(SYS_read, descriptor, buffer, count);
    record_read(result);
    return result;
}

ssize_t write(int descriptor, const void *buffer, size_t count) {
    ssize_t result = syscall(SYS_write, descriptor, buffer, count);
    record_write(result);
    return result;
}

ssize_t pread(int descriptor, void *buffer, size_t count, off_t offset) {
    ssize_t result = syscall(SYS_pread64, descriptor, buffer, count, offset);
    record_read(result);
    return result;
}

ssize_t pread64(int descriptor, void *buffer, size_t count, off64_t offset) {
    ssize_t result = syscall(SYS_pread64, descriptor, buffer, count, offset);
    record_read(result);
    return result;
}

ssize_t pwrite(int descriptor, const void *buffer, size_t count, off_t offset) {
    ssize_t result = syscall(SYS_pwrite64, descriptor, buffer, count, offset);
    record_write(result);
    return result;
}

ssize_t pwrite64(int descriptor, const void *buffer, size_t count, off64_t offset) {
    ssize_t result = syscall(SYS_pwrite64, descriptor, buffer, count, offset);
    record_write(result);
    return result;
}

ssize_t readv(int descriptor, const struct iovec *vectors, int count) {
    ssize_t result = syscall(SYS_readv, descriptor, vectors, count);
    record_read(result);
    return result;
}

ssize_t writev(int descriptor, const struct iovec *vectors, int count) {
    ssize_t result = syscall(SYS_writev, descriptor, vectors, count);
    record_write(result);
    return result;
}

__attribute__((destructor)) static void dump_measurement(void) {
    __atomic_store_n(&shim_enabled, 0, __ATOMIC_RELAXED);
    const char *path = getenv("SPROCKET_PERF_SHIM_OUT");
    if (path == NULL || path[0] == '\0') {
        return;
    }
    int descriptor = (int)syscall(
        SYS_openat, AT_FDCWD, path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (descriptor < 0) {
        return;
    }
    char buffer[1024];
    int length = snprintf(
        buffer,
        sizeof(buffer),
        "allocations=%llu\n"
        "allocation_bytes=%llu\n"
        "deallocations=%llu\n"
        "reallocations=%llu\n"
        "read_calls=%llu\n"
        "read_bytes=%llu\n"
        "write_calls=%llu\n"
        "write_bytes=%llu\n",
        __atomic_load_n(&allocation_calls, __ATOMIC_RELAXED),
        __atomic_load_n(&allocation_bytes, __ATOMIC_RELAXED),
        __atomic_load_n(&deallocation_calls, __ATOMIC_RELAXED),
        __atomic_load_n(&reallocation_calls, __ATOMIC_RELAXED),
        __atomic_load_n(&read_calls, __ATOMIC_RELAXED),
        __atomic_load_n(&read_bytes, __ATOMIC_RELAXED),
        __atomic_load_n(&write_calls, __ATOMIC_RELAXED),
        __atomic_load_n(&write_bytes, __ATOMIC_RELAXED));
    if (length > 0) {
        size_t remaining = (size_t)length;
        const char *cursor = buffer;
        while (remaining > 0) {
            ssize_t written = syscall(SYS_write, descriptor, cursor, remaining);
            if (written <= 0) {
                break;
            }
            cursor += written;
            remaining -= (size_t)written;
        }
    }
    syscall(SYS_close, descriptor);
}
