// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

// The few declarations of Android's NDK and C library that the C files here use, so that Clang alone can build it.
// These are stable parts of Android's ABI.

#pragma once

typedef signed int int32_t;
typedef unsigned char uint8_t;
typedef unsigned short uint16_t;
typedef unsigned int uint32_t;
typedef long long int64_t;
typedef unsigned long uint64_t;
typedef __SIZE_TYPE__ size_t;
typedef long ssize_t;
#define NULL ((void *)0)

// ---- libc

typedef long pthread_t;
typedef struct { int32_t opaque[10]; } pthread_mutex_t;  // all zeros is an unlocked one
#define PTHREAD_MUTEX_INITIALIZER {{0}}
typedef struct {
  const char *dli_fname;
  void *dli_fbase;
  const char *dli_sname;
  void *dli_saddr;
} Dl_info;

int pthread_create(pthread_t *, const void *, void *(*)(void *), void *);
int pthread_join(pthread_t, void **);
int pthread_mutex_lock(pthread_mutex_t *);
int pthread_mutex_unlock(pthread_mutex_t *);
int dladdr(const void *, Dl_info *);
int pipe2(int[2], int);
int dup2(int, int);
int close(int);
int fork(void);
int execve(const char *, char *const[], char *const[]);
int kill(int, int);
int waitpid(int, int *, int);
int prctl(int, ...);
int chdir(const char *);
int access(const char *, int);
int open(const char *, int, ...);
int ioctl(int, unsigned long, ...);
struct pollfd { int fd; short events, revents; };
int poll(struct pollfd *, unsigned long, int);
int setgroups(size_t, const uint32_t *);
int setgid(uint32_t);
int setuid(uint32_t);
uint32_t getuid(void);
int setsid(void);
void (*signal(int, void (*)(int)))(int);
int atoi(const char *);
int strcmp(const char *, const char *);
void *calloc(size_t, size_t);
void __libc_init(void *, void (*)(void), int (*)(int, char **, char **), const void *) __attribute__((noreturn));
void *dlopen(const char *, int);
void *dlsym(void *, const char *);
const char *dlerror(void);
int fcntl(int, int, ...);
void _exit(int) __attribute__((noreturn));
ssize_t read(int, void *, size_t);
ssize_t write(int, const void *, size_t);
void *malloc(size_t);
void free(void *);
void *memcpy(void *, const void *, size_t);
void *memset(void *, int, size_t);
void *memmove(void *, const void *, size_t);
size_t strlen(const char *);
int snprintf(char *, size_t, const char *, ...);
extern char **environ;

#define O_CLOEXEC 02000000
#define O_NONBLOCK 04000
#define F_SETFL 4
#define O_RDONLY 0
#define O_WRONLY 1
#define O_RDWR 2
#define RTLD_NOW 2
#define POLLIN 1
#define POLLERR 8
#define POLLHUP 16
#define SIGKILL 9
#define SIGPIPE 13
#define SIG_IGN ((void (*)(int))1)
#define PR_SET_PDEATHSIG 1

// ---- liblog

int __android_log_write(int priority, const char *tag, const char *text);
#define ANDROID_LOG_INFO 4
#define ANDROID_LOG_ERROR 6

// ---- libandroid

typedef struct ANativeWindow ANativeWindow;
typedef struct AInputQueue AInputQueue;
typedef struct AInputEvent AInputEvent;
typedef struct ALooper ALooper;
typedef struct { int32_t left, top, right, bottom; } ARect;
typedef struct {
  int32_t width, height, stride, format;
  void *bits;
  uint32_t reserved[6];
} ANativeWindow_Buffer;

typedef struct ANativeActivity ANativeActivity;
typedef struct {
  void (*onStart)(ANativeActivity *);
  void (*onResume)(ANativeActivity *);
  void *(*onSaveInstanceState)(ANativeActivity *, size_t *);
  void (*onPause)(ANativeActivity *);
  void (*onStop)(ANativeActivity *);
  void (*onDestroy)(ANativeActivity *);
  void (*onWindowFocusChanged)(ANativeActivity *, int);
  void (*onNativeWindowCreated)(ANativeActivity *, ANativeWindow *);
  void (*onNativeWindowResized)(ANativeActivity *, ANativeWindow *);
  void (*onNativeWindowRedrawNeeded)(ANativeActivity *, ANativeWindow *);
  void (*onNativeWindowDestroyed)(ANativeActivity *, ANativeWindow *);
  void (*onInputQueueCreated)(ANativeActivity *, AInputQueue *);
  void (*onInputQueueDestroyed)(ANativeActivity *, AInputQueue *);
  void (*onContentRectChanged)(ANativeActivity *, const ARect *);
  void (*onConfigurationChanged)(ANativeActivity *);
  void (*onLowMemory)(ANativeActivity *);
} ANativeActivityCallbacks;

struct ANativeActivity {
  ANativeActivityCallbacks *callbacks;
  void *vm;
  void *env;
  void *clazz;
  const char *internalDataPath;
  const char *externalDataPath;
  int32_t sdkVersion;
  void *instance;
  void *assetManager;
  const char *obbPath;
};

void ANativeActivity_finish(ANativeActivity *);
int32_t ANativeWindow_getWidth(ANativeWindow *);
int32_t ANativeWindow_getHeight(ANativeWindow *);
int32_t ANativeWindow_setBuffersGeometry(ANativeWindow *, int32_t width, int32_t height, int32_t format);
int32_t ANativeWindow_lock(ANativeWindow *, ANativeWindow_Buffer *, ARect *);
int32_t ANativeWindow_unlockAndPost(ANativeWindow *);
typedef struct ASurfaceTransaction ASurfaceTransaction;
ASurfaceTransaction *ASurfaceTransaction_create(void);
void ASurfaceTransaction_delete(ASurfaceTransaction *);
void ASurfaceTransaction_apply(ASurfaceTransaction *);
void ASurfaceTransaction_reparent(ASurfaceTransaction *, void *control, void *parent);
void ASurfaceTransaction_setVisibility(ASurfaceTransaction *, void *control, signed char);
void ASurfaceTransaction_setZOrder(ASurfaceTransaction *, void *control, int32_t);
ALooper *ALooper_forThread(void);
void AInputQueue_attachLooper(AInputQueue *, ALooper *, int ident, int (*)(int, int, void *), void *);
void AInputQueue_detachLooper(AInputQueue *);
int32_t AInputQueue_getEvent(AInputQueue *, AInputEvent **);
int32_t AInputQueue_preDispatchEvent(AInputQueue *, AInputEvent *);
void AInputQueue_finishEvent(AInputQueue *, AInputEvent *, int handled);
int32_t AInputEvent_getType(const AInputEvent *);
int32_t AKeyEvent_getAction(const AInputEvent *);
int32_t AKeyEvent_getKeyCode(const AInputEvent *);
int32_t AMotionEvent_getAction(const AInputEvent *);
size_t AMotionEvent_getPointerCount(const AInputEvent *);
int32_t AMotionEvent_getPointerId(const AInputEvent *, size_t);
size_t AMotionEvent_getHistorySize(const AInputEvent *event);
float AMotionEvent_getHistoricalX(const AInputEvent *event, size_t pointer_index, size_t history_index);
float AMotionEvent_getHistoricalY(const AInputEvent *event, size_t pointer_index, size_t history_index);
float AMotionEvent_getX(const AInputEvent *, size_t);
float AMotionEvent_getY(const AInputEvent *, size_t);

#define WINDOW_FORMAT_RGBX_8888 2
#define AINPUT_EVENT_TYPE_KEY 1
#define AINPUT_EVENT_TYPE_MOTION 2
#define AKEYCODE_BACK 4
