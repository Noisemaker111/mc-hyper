/* JVMTI agent for `tools/jvm-record.ts`: names every native HotSpot binds and hooks it with
   runtime-hook before its first call. JVMTI knows the Java name and signature of an address;
   runtime-hook records what the calls pass and return. */
#include <dlfcn.h>
#include <jvmti.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int64_t (*rh)(const char *, size_t, char *, size_t);
static jvmtiEnv *jvmti;
static FILE *binds;
static int limit = 3;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
/* Binds seen before JVMTI can name methods. */
static struct { jmethodID method; void *address; } early[4096];
static int early_count, early_lost, named;

/* `"p0=arg2:i32"` for each Java parameter: sysv passes integers and floats in separate
   registers, after the JNIEnv and the receiver. `ret` gets the return capture. */
static void captures(const char *signature, char *cap, size_t n, char *ret, size_t rn) {
    int integer = 2, floating = 0, index = 0;
    size_t used = 0;
    const char *p = signature + 1;
    cap[0] = ret[0] = 0;
    for (; *p != ')' && *p; index++) {
        const char *type = NULL;
        char c = *p;
        if (c == 'Z' || c == 'B') type = c == 'Z' ? "u8" : "i8";
        else if (c == 'C') type = "u16";
        else if (c == 'S') type = "i16";
        else if (c == 'I') type = "i32";
        else if (c == 'J') type = "i64";
        else if (c != 'F' && c != 'D') type = "ptr";
        while (*p == '[') p++;
        if (*p == 'L') p = strchr(p, ';');
        p++;
        if (!type && floating < 8)
            used += snprintf(cap + used, n - used, "%s\"p%d=farg%d:%s\"", used ? "," : "", index, floating++, c == 'F' ? "f32" : "f64");
        else if (type)
            used += snprintf(cap + used, n - used, "%s\"p%d=arg%d:%s\"", used ? "," : "", index, integer++, type);
        if (used >= n - 64) break;
    }
    const char *r = strchr(signature, ')') + 1;
    const char *type = *r == 'V' ? NULL : *r == 'Z' ? "u8" : *r == 'B' ? "i8" : *r == 'C' ? "u16" : *r == 'S' ? "i16"
                       : *r == 'I' ? "i32" : *r == 'J' ? "i64" : *r == 'F' ? "f32" : *r == 'D' ? "f64" : "ptr";
    if (type) snprintf(ret, rn, "\"ret=%s:%s\"", *r == 'F' || *r == 'D' ? "retf" : "ret", type);
}

static void hook(JNIEnv *jni, jmethodID method, void *address) {
    char *name = NULL, *signature = NULL, *owner = NULL;
    jclass declaring = NULL;
    jint modifiers = 0;
    if ((*jvmti)->GetMethodName(jvmti, method, &name, &signature, NULL) != JVMTI_ERROR_NONE ||
        (*jvmti)->GetMethodDeclaringClass(jvmti, method, &declaring) != JVMTI_ERROR_NONE ||
        (*jvmti)->GetClassSignature(jvmti, declaring, &owner, NULL) != JVMTI_ERROR_NONE) {
        fprintf(binds, "{\"unnamed\":\"%p\"}\n", address);
        goto done;
    }
    (*jvmti)->GetMethodModifiers(jvmti, method, &modifiers);
    size_t owner_length = strlen(owner);
    if (owner[0] == 'L' && owner[owner_length - 1] == ';') owner[owner_length - 1] = 0;
    const char *class_name = owner[0] == 'L' ? owner + 1 : owner;

    char cap[4096], ret[64], command[8192], reply[8192];
    captures(signature, cap, sizeof cap, ret, sizeof ret);
    int n = snprintf(command, sizeof command,
                     "{\"cmd\":\"hook\",\"target\":\"%p\",\"name\":\"%s.%s%s\",\"limit\":%d,\"cap\":[%s],\"out\":[%s]}",
                     address, class_name, name, signature, limit, cap, ret);
    int64_t got = -1;
    /* On a loaded machine a thread can miss the stop deadline; the function was left as it was. */
    for (int attempt = 0; attempt < 4; attempt++) {
        got = n < (int)sizeof command ? rh(command, (size_t)n, reply, sizeof reply - 1) : -1;
        if (got < 0 || got >= (int64_t)sizeof reply) got = snprintf(reply, sizeof reply, "{\"ok\":false,\"error\":\"no reply\"}");
        while (got > 0 && reply[got - 1] == '\n') got--;
        reply[got] = 0;
        if (!strstr(reply, "did not stop")) break;
    }
    fprintf(binds, "{\"class\":\"%s\",\"name\":\"%s\",\"desc\":\"%s\",\"static\":%s,\"address\":\"%p\",\"hook\":%s}\n",
            class_name, name, signature, modifiers & 0x8 ? "true" : "false", address, reply);
done:
    fflush(binds);
    if (declaring) (*jni)->DeleteLocalRef(jni, declaring);
    if (name) (*jvmti)->Deallocate(jvmti, (unsigned char *)name);
    if (signature) (*jvmti)->Deallocate(jvmti, (unsigned char *)signature);
    if (owner) (*jvmti)->Deallocate(jvmti, (unsigned char *)owner);
}

static void JNICALL on_bind(jvmtiEnv *env, JNIEnv *jni, jthread thread, jmethodID method, void *address, void **replace) {
    pthread_mutex_lock(&lock);
    if (named && jni) {
        hook(jni, method, address);
    } else if (early_count < (int)(sizeof early / sizeof early[0])) {
        early[early_count].method = method;
        early[early_count++].address = address;
    } else {
        early_lost++;
    }
    pthread_mutex_unlock(&lock);
}

static void JNICALL on_start(jvmtiEnv *env, JNIEnv *jni) {
    pthread_mutex_lock(&lock);
    named = 1;
    for (int i = 0; i < early_count; i++) hook(jni, early[i].method, early[i].address);
    /* These ran unhooked until now. */
    fprintf(binds, "{\"early\":%d,\"lost\":%d}\n", early_count, early_lost);
    fflush(binds);
    pthread_mutex_unlock(&lock);
}

JNIEXPORT jint JNICALL Agent_OnLoad(JavaVM *vm, char *options, void *reserved) {
    rh = (int64_t (*)(const char *, size_t, char *, size_t))dlsym(RTLD_DEFAULT, "rhb_run");
    if (!rh) {
        fprintf(stderr, "jvm-record: rhb_run is missing: preload a current libruntime_hook.so\n");
        return JNI_ERR;
    }
    const char *out = getenv("JVM_RECORD_BINDS");
    if (!out || !(binds = fopen(out, "we"))) return JNI_ERR;
    if (options && options[0]) limit = atoi(options);
    if ((*vm)->GetEnv(vm, (void **)&jvmti, JVMTI_VERSION_1_2) != JNI_OK) return JNI_ERR;
    jvmtiCapabilities capabilities = {0};
    capabilities.can_generate_native_method_bind_events = 1;
    capabilities.can_generate_early_vmstart = 1;
    if ((*jvmti)->AddCapabilities(jvmti, &capabilities) != JVMTI_ERROR_NONE) return JNI_ERR;
    jvmtiEventCallbacks callbacks = {0};
    callbacks.NativeMethodBind = on_bind;
    callbacks.VMStart = on_start;
    (*jvmti)->SetEventCallbacks(jvmti, &callbacks, sizeof callbacks);
    (*jvmti)->SetEventNotificationMode(jvmti, JVMTI_ENABLE, JVMTI_EVENT_NATIVE_METHOD_BIND, NULL);
    (*jvmti)->SetEventNotificationMode(jvmti, JVMTI_ENABLE, JVMTI_EVENT_VM_START, NULL);
    return JNI_OK;
}
