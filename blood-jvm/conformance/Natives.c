/* The library of Natives.java: a caller of the JNI functions, as any mod's or plugin's library is. */
#include <jni.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

#define N(ret, name) JNIEXPORT ret JNICALL Java_Natives_##name
static JavaVM *vm;
static jclass self;
static jweak weak;

static jint later(JNIEnv *env, jclass c, jint x) { return x * 3; }

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *v, void *reserved) {
    JNIEnv *env;
    vm = v;
    if ((*v)->GetEnv(v, (void **)&env, JNI_VERSION_1_8) != JNI_OK) return -1;
    self = (*env)->NewGlobalRef(env, (*env)->FindClass(env, "Natives"));
    JNINativeMethod m = {"registered", "(I)I", (void *)later};
    if ((*env)->RegisterNatives(env, self, &m, 1)) return -1;
    return JNI_VERSION_1_8;
}

/* More arguments than registers of either kind. */
N(jstring, many)(JNIEnv *env, jclass c, jint a, jlong b, jbyte d, jshort e, jchar f, jboolean g, jlong h, jfloat i, jdouble j,
                 jdouble k, jdouble l, jdouble m, jdouble n, jdouble o, jdouble p, jfloat q, jdouble r) {
    char out[400];
    snprintf(out, sizeof out, "%d %lld %d %d %d %d %lld %g %g %g %g %g %g %g %g %g %g", a, (long long)b, d, e, f, g, (long long)h,
             i, j, k, l, m, n, o, p, q, r);
    return (*env)->NewStringUTF(env, out);
}
N(jbyte, small)(JNIEnv *env, jclass c, jint x) { return (jbyte)x; }
N(jfloat, half)(JNIEnv *env, jclass c, jfloat x) { return x / 2; }
N(jint, over__I)(JNIEnv *env, jclass c, jint x) { return x + 1; }
N(jint, over__Ljava_lang_String_2)(JNIEnv *env, jclass c, jstring s) { return (*env)->GetStringLength(env, s); }
N(jint, a_1name)(JNIEnv *env, jclass c) { return 7; }

static jdouble with_list(JNIEnv *env, jobject o, jmethodID m, ...) {
    va_list args;
    va_start(args, m);
    jdouble got = (*env)->CallDoubleMethodV(env, o, m, args);
    va_end(args);
    return got;
}

/* The three ways to pass arguments, enough of them to reach the stack, and the three ways to choose the method. */
N(jstring, calls)(JNIEnv *env, jobject o) {
    jclass c = (*env)->GetObjectClass(env, o);
    jmethodID m = (*env)->GetMethodID(env, c, "sum", "(IJFDBZCSIJDDDDDDDF)D");
    jdouble a = (*env)->CallDoubleMethod(env, o, m, 1, (jlong)2, 3.5, 4.25, -5, 1, 'x', -300, 9, (jlong)10, 11., 12., 13., 14., 15., 16., 17., 18.5);
    jdouble b = with_list(env, o, m, 1, (jlong)2, 3.5, 4.25, -5, 1, 'x', -300, 9, (jlong)10, 11., 12., 13., 14., 15., 16., 17., 18.5);
    jvalue v[18] = {{.i = 1}, {.j = 2}, {.f = 3.5f}, {.d = 4.25}, {.b = -5}, {.z = 1}, {.c = 'x'}, {.s = -300}, {.i = 9}, {.j = 10},
                    {.d = 11}, {.d = 12}, {.d = 13}, {.d = 14}, {.d = 15}, {.d = 16}, {.d = 17}, {.f = 18.5f}};
    jdouble d = (*env)->CallDoubleMethodA(env, o, m, v);
    jmethodID who = (*env)->GetMethodID(env, self, "who", "()Ljava/lang/String;");
    const char *mine = (*env)->GetStringUTFChars(env, (*env)->CallObjectMethod(env, o, who), 0);
    const char *base = (*env)->GetStringUTFChars(env, (*env)->CallNonvirtualObjectMethod(env, o, self, who), 0);
    jmethodID twice = (*env)->GetStaticMethodID(env, self, "twice", "(F)F");
    char out[200];
    snprintf(out, sizeof out, "%g %g %g %s %s %g", a, b, d, mine, base, (*env)->CallStaticFloatMethod(env, self, twice, 2.25));
    return (*env)->NewStringUTF(env, out);
}

/* Java calls this, this calls Java, and that calls this again. */
N(jint, nest)(JNIEnv *env, jclass c, jint n) {
    volatile jint kept = n * 7;
    jint below = n == 0 ? 0 : (*env)->CallStaticIntMethod(env, c, (*env)->GetStaticMethodID(env, c, "nestBack", "(I)I"), n - 1);
    return below + kept;
}

N(jstring, fields)(JNIEnv *env, jobject o) {
    jclass c = (*env)->GetObjectClass(env, o);
    jfieldID f = (*env)->GetFieldID(env, c, "real", "F"), b = (*env)->GetFieldID(env, c, "tiny", "B");
    jfieldID t = (*env)->GetFieldID(env, c, "text", "Ljava/lang/String;"), s = (*env)->GetStaticFieldID(env, self, "total", "J");
    char out[200];
    snprintf(out, sizeof out, "%g %d %lld", (*env)->GetFloatField(env, o, f), (*env)->GetByteField(env, o, b), (long long)(*env)->GetStaticLongField(env, self, s));
    (*env)->SetFloatField(env, o, f, 9.5f);
    (*env)->SetByteField(env, o, b, -9);
    (*env)->SetObjectField(env, o, t, (*env)->NewStringUTF(env, "set"));
    (*env)->SetStaticLongField(env, self, s, 1LL << 40);
    return (*env)->NewStringUTF(env, out);
}

N(jint, arrays)(JNIEnv *env, jclass c, jintArray ints, jdoubleArray reals, jobjectArray names, jbooleanArray flags) {
    jsize n = (*env)->GetArrayLength(env, ints);
    jint *p = (*env)->GetIntArrayElements(env, ints, 0), sum = 0;
    for (jsize i = 0; i < n; i++) sum += p[i], p[i] = -p[i];
    (*env)->ReleaseIntArrayElements(env, ints, p, 0);
    jdouble *r = (*env)->GetPrimitiveArrayCritical(env, reals, 0);
    r[1] = r[0] * 2;
    (*env)->ReleasePrimitiveArrayCritical(env, reals, r, 0);
    jboolean set[2] = {JNI_TRUE, JNI_TRUE};
    (*env)->SetBooleanArrayRegion(env, flags, 1, 2, set);
    (*env)->SetObjectArrayElement(env, names, 1, (*env)->GetObjectArrayElement(env, names, 0));
    return sum;
}

/* What throws is left pending: 1 what it was, 2 and it is cleared, 3 a bad store, 4 one of its own. */
N(jstring, throwing)(JNIEnv *env, jclass c, jint how, jobjectArray names, jintArray ints) {
    jint two[2];
    if (how == 1) (*env)->GetIntArrayRegion(env, ints, 3, 2, two);
    if (how == 2) {
        (*env)->CallStaticVoidMethod(env, c, (*env)->GetStaticMethodID(env, c, "fails", "()V"));
        jboolean was = (*env)->ExceptionCheck(env);
        jthrowable e = (*env)->ExceptionOccurred(env);
        (*env)->ExceptionClear(env);
        jclass state = (*env)->FindClass(env, "java/lang/IllegalStateException");
        if (was && (*env)->IsInstanceOf(env, e, state) && !(*env)->ExceptionCheck(env)) return (*env)->NewStringUTF(env, "cleared");
    }
    if (how == 3) (*env)->SetObjectArrayElement(env, names, 0, ints);
    if (how == 4) (*env)->ThrowNew(env, (*env)->FindClass(env, "java/util/NoSuchElementException"), "native says no");
    if (how == 5) (*env)->GetMethodID(env, c, "nowhere", "()V");
    if (how == 6) (*env)->FindClass(env, "no/such/Type");
    return 0;
}

N(jstring, text)(JNIEnv *env, jclass c, jstring s) {
    const char *u = (*env)->GetStringUTFChars(env, s, 0);
    const jchar *w = (*env)->GetStringChars(env, s, 0);
    char out[300], hex[100] = "", part[40] = {0};
    for (const char *p = u; *p; p++) sprintf(hex + strlen(hex), "%02x", (unsigned char)*p);
    (*env)->GetStringUTFRegion(env, s, 1, 2, part);
    snprintf(out, sizeof out, "%s %d %d %x %s ", hex, (*env)->GetStringLength(env, s), (*env)->GetStringUTFLength(env, s), w[1], part);
    strcat(out, u);
    (*env)->ReleaseStringUTFChars(env, s, u);
    (*env)->ReleaseStringChars(env, s, w);
    return (*env)->NewStringUTF(env, out);
}

static char memory[16];
N(jobject, direct)(JNIEnv *env, jclass c) { return (*env)->NewDirectByteBuffer(env, memory, sizeof memory); }
N(jint, written)(JNIEnv *env, jclass c, jobject b) {
    return (*env)->GetDirectBufferAddress(env, b) == memory ? memory[3] * 100 + (int)(*env)->GetDirectBufferCapacity(env, b) : -1;
}

N(void, hold)(JNIEnv *env, jclass c, jobject o) { weak = (*env)->NewWeakGlobalRef(env, o); }
N(jboolean, gone)(JNIEnv *env, jclass c) { return (*env)->IsSameObject(env, weak, 0); }

/* A thread of the library's own asks for an env it has not attached for. */
static void *stranger(void *got) {
    void *env = &env;
    *(jint *)got = (*vm)->GetEnv(vm, &env, JNI_VERSION_1_8);
    return 0;
}
N(jint, unattached)(JNIEnv *env, jclass c) {
    pthread_t t;
    jint got = 0;
    pthread_create(&t, 0, stranger, &got);
    pthread_join(t, 0);
    return got;
}

N(jstring, classes)(JNIEnv *env, jobject o) {
    jclass c = (*env)->GetObjectClass(env, o), up = (*env)->GetSuperclass(env, c), text = (*env)->FindClass(env, "[Ljava/lang/String;");
    jclass list = (*env)->FindClass(env, "java/util/ArrayList");
    jobject made = (*env)->NewObject(env, list, (*env)->GetMethodID(env, list, "<init>", "(I)V"), 4);
    jmethodID add = (*env)->GetMethodID(env, (*env)->FindClass(env, "java/util/List"), "add", "(Ljava/lang/Object;)Z");
    (*env)->CallBooleanMethod(env, made, add, (*env)->NewObjectArray(env, 3, (*env)->FindClass(env, "java/lang/String"), 0));
    (*env)->MonitorEnter(env, o);
    (*env)->MonitorExit(env, o);
    char out[100];
    snprintf(out, sizeof out, "%d%d%d%d %d", (*env)->IsSameObject(env, up, self), (*env)->IsAssignableFrom(env, c, up), (*env)->IsAssignableFrom(env, up, c),
             (*env)->IsInstanceOf(env, (*env)->CallObjectMethod(env, made, (*env)->GetMethodID(env, list, "get", "(I)Ljava/lang/Object;"), 0), text),
             (*env)->CallIntMethod(env, made, (*env)->GetMethodID(env, list, "size", "()I")));
    return (*env)->NewStringUTF(env, out);
}
