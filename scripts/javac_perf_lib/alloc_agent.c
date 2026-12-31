#include <jni.h>
#include <jvmti.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/*
 * JVMTI agent that counts Java heap allocations made by the measured JVM.
 *
 * The benchmark runs the JVM with -XX:-UseTLAB so allocations take the VM slow
 * path and produce VMObjectAlloc events. Counts are written to the path in
 * SPROCKET_PERF_ALLOC_OUT when the VM exits.
 */

static jvmtiEnv *active_jvmti;
static unsigned long long allocation_calls;
static unsigned long long allocation_bytes;

static void JNICALL on_vm_object_alloc(
    jvmtiEnv *jvmti,
    JNIEnv *env,
    jthread thread,
    jobject object,
    jclass object_class,
    jlong size) {
    (void)jvmti;
    (void)env;
    (void)thread;
    (void)object;
    (void)object_class;
    __atomic_fetch_add(&allocation_calls, 1ULL, __ATOMIC_RELAXED);
    if (size > 0) {
        __atomic_fetch_add(&allocation_bytes, (unsigned long long)size, __ATOMIC_RELAXED);
    }
}

static void JNICALL on_vm_init(jvmtiEnv *jvmti, JNIEnv *env, jthread thread) {
    (void)env;
    (void)thread;
    if (active_jvmti != NULL) {
        (*active_jvmti)->SetEventNotificationMode(
            active_jvmti, JVMTI_ENABLE, JVMTI_EVENT_VM_OBJECT_ALLOC, NULL);
    }
    (void)jvmti;
}

static void JNICALL on_vm_death(jvmtiEnv *jvmti, JNIEnv *env) {
    (void)jvmti;
    (void)env;
    const char *path = getenv("SPROCKET_PERF_ALLOC_OUT");
    if (path == NULL || path[0] == '\0') {
        return;
    }
    FILE *handle = fopen(path, "w");
    if (handle == NULL) {
        return;
    }
    fprintf(
        handle,
        "allocations=%llu\nallocation_bytes=%llu\n",
        __atomic_load_n(&allocation_calls, __ATOMIC_RELAXED),
        __atomic_load_n(&allocation_bytes, __ATOMIC_RELAXED));
    fclose(handle);
}

JNIEXPORT jint JNICALL Agent_OnLoad(JavaVM *vm, char *options, void *reserved) {
    (void)options;
    (void)reserved;
    jvmtiEnv *jvmti = NULL;
    if ((*vm)->GetEnv(vm, (void **)&jvmti, JVMTI_VERSION_1_2) != JNI_OK || jvmti == NULL) {
        return JNI_ERR;
    }
    jvmtiCapabilities capabilities;
    memset(&capabilities, 0, sizeof(capabilities));
    capabilities.can_generate_vm_object_alloc_events = 1;
    if ((*jvmti)->AddCapabilities(jvmti, &capabilities) != JVMTI_ERROR_NONE) {
        return JNI_ERR;
    }
    jvmtiEventCallbacks callbacks;
    memset(&callbacks, 0, sizeof(callbacks));
    callbacks.VMObjectAlloc = on_vm_object_alloc;
    callbacks.VMInit = on_vm_init;
    callbacks.VMDeath = on_vm_death;
    if ((*jvmti)->SetEventCallbacks(jvmti, &callbacks, (jint)sizeof(callbacks)) !=
        JVMTI_ERROR_NONE) {
        return JNI_ERR;
    }
    if ((*jvmti)->SetEventNotificationMode(
            jvmti, JVMTI_ENABLE, JVMTI_EVENT_VM_INIT, NULL) != JVMTI_ERROR_NONE) {
        return JNI_ERR;
    }
    if ((*jvmti)->SetEventNotificationMode(
            jvmti, JVMTI_ENABLE, JVMTI_EVENT_VM_DEATH, NULL) != JVMTI_ERROR_NONE) {
        return JNI_ERR;
    }
    active_jvmti = jvmti;
    return JNI_OK;
}
