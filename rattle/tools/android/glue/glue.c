// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

// Runs a program as an Android app, with no Java. Android's own NativeActivity loads this library, and
// show.h does the rest with the program that lies beside it.

#include "show.h"

#define PROGRAM "libprogram.so"
#define RUNTIME "libscreen.so"

typedef struct {
  App app;
  ANativeActivity *activity;
  AInputQueue *queue;
  int is_handed_over;
} Glue;

static void finish(App *app) { ANativeActivity_finish(((Glue *)app)->activity); }

// ---- Input

static void send_pointer(App *app, uint32_t kind, const AInputEvent *event, size_t index) {
  send_position(app, kind, AMotionEvent_getX(event, index), AMotionEvent_getY(event, index),
                AMotionEvent_getPointerId(event, index));
}

// Android puts the moves since the last frame of the screen in one event.
static void send_moves(App *app, const AInputEvent *event) {
  size_t pointers = AMotionEvent_getPointerCount(event), moves = AMotionEvent_getHistorySize(event);
  for (size_t move = 0; move < moves; move++) {
    for (size_t i = 0; i < pointers; i++) {
      send_position(app, EVENT_MOVE, AMotionEvent_getHistoricalX(event, i, move),
                    AMotionEvent_getHistoricalY(event, i, move), AMotionEvent_getPointerId(event, i));
    }
  }
  for (size_t i = 0; i < pointers; i++) send_pointer(app, EVENT_MOVE, event, i);
}

static int on_motion(App *app, const AInputEvent *event) {
  int32_t action = AMotionEvent_getAction(event);
  size_t index = (size_t)(action >> 8 & 255);
  switch (action & 255) {
    case 0:  // the first pointer goes down
    case 5: send_pointer(app, EVENT_DOWN, event, index); return 1;
    case 1:  // the last one goes up, or Android takes the gesture for itself
    case 3:
    case 6: send_pointer(app, EVENT_UP, event, index); return 1;
    case 2: send_moves(app, event); return 1;
  }
  return 0;
}

static int on_key(App *app, const AInputEvent *event) {
  int32_t code = AKeyEvent_getKeyCode(event);
  if (code == AKEYCODE_BACK) return 0;  // Android then closes the app
  send(app, AKeyEvent_getAction(event) == 0 ? EVENT_KEY_DOWN : EVENT_KEY_UP, code, 0, 0);
  return 0;
}

static int on_input(int from, int events, void *data) {
  Glue *glue = data;
  App *app = &glue->app;
  (void)from, (void)events;
  AInputEvent *event;
  while (glue->queue && AInputQueue_getEvent(glue->queue, &event) >= 0) {
    if (AInputQueue_preDispatchEvent(glue->queue, event)) continue;
    int handled = AInputEvent_getType(event) == AINPUT_EVENT_TYPE_MOTION ? on_motion(app, event) : on_key(app, event);
    AInputQueue_finishEvent(glue->queue, event, handled);
  }
  return 1;
}

// ---- NativeActivity's callbacks, all on the app's main thread

static void on_window(ANativeActivity *activity, ANativeWindow *window) { set_window(activity->instance, window); }

static void on_window_lost(ANativeActivity *activity, ANativeWindow *window) {
  (void)window;
  set_window(activity->instance, NULL);
}

static void on_queue(ANativeActivity *activity, AInputQueue *queue) {
  Glue *glue = activity->instance;
  glue->queue = queue;
  AInputQueue_attachLooper(queue, ALooper_forThread(), 1, on_input, glue);
}

static void on_queue_lost(ANativeActivity *activity, AInputQueue *queue) {
  Glue *glue = activity->instance;
  AInputQueue_detachLooper(queue);
  glue->queue = NULL;
}

static void on_pause(ANativeActivity *activity) { send(activity->instance, EVENT_PAUSE, 0, 0, 0); }

static void on_resume(ANativeActivity *activity) { send(activity->instance, EVENT_RESUME, 0, 0, 0); }

static void on_destroy(ANativeActivity *activity) {
  Glue *glue = activity->instance;
  App *app = &glue->app;
  pthread_mutex_lock(&app->lock);
  app->is_closing = 1;
  if (app->child > 0) kill(app->child, SIGKILL);
  pthread_mutex_unlock(&app->lock);
  // The runtime has the screen now, so nothing of this process, which Android gave a Java runtime, is needed.
  if (glue->is_handed_over) _exit(0);
  if (app->has_reader) pthread_join(app->reader, NULL);
  if (app->has_logger) pthread_join(app->logger, NULL);
  close(app->input);
  close(app->output);
  close(app->errors);
  free(app->pixels);
  free(glue);
}

// ---- Starting the program

// The runtime says this once it has the screen.
static void on_ready(App *app) {
  Glue *glue = (Glue *)app;
  glue->is_handed_over = 1;
  ANativeActivity_finish(glue->activity);
}

static int start(Glue *glue) {
  Dl_info own;
  if (!dladdr((void *)start, &own)) return 0;
  size_t folder = strlen(own.dli_fname);
  while (folder && own.dli_fname[folder - 1] != '/') folder--;
  char program[1024], runtime[1024];
  if (folder + sizeof RUNTIME > sizeof program) return 0;
  memcpy(program, own.dli_fname, folder);
  memcpy(program + folder, PROGRAM, sizeof PROGRAM);
  memcpy(runtime, own.dli_fname, folder);
  memcpy(runtime + folder, RUNTIME, sizeof RUNTIME);

  const char *data = glue->activity->internalDataPath;
  if (access(runtime, 0) != 0) {
    char *arguments[] = {program, NULL};
    return start_program(&glue->app, arguments, data);
  }
  // `package --root` puts the runtime of screen.c into the app. Root's shell starts it, and it runs the
  // program as this app's user. None of these paths has a quote in it.
  char command[4096];
  snprintf(command, sizeof command, "exec '%s' --app %d '%s' '%s'", runtime, getuid(), program, data);
  char *arguments[] = {"/system/bin/sh", "-c", "su -c \"$1\" 2>&1 || echo 'This app needs root access, and got none.'", "rattle", command, NULL};
  glue->app.ready = on_ready;
  return start_program(&glue->app, arguments, data);
}

__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity *activity, void *state,
                                                                     size_t size) {
  (void)state, (void)size;
  Glue *glue = malloc(sizeof *glue);
  if (!glue) { ANativeActivity_finish(activity); return; }
  memset(glue, 0, sizeof *glue);
  glue->activity = activity;
  App *app = &glue->app;
  app->finish = finish;
  app->columns = 48;
  app->input = app->output = app->errors = -1;
  activity->instance = glue;
  activity->callbacks->onNativeWindowCreated = on_window;
  activity->callbacks->onNativeWindowResized = on_window;
  activity->callbacks->onNativeWindowRedrawNeeded = on_window;
  activity->callbacks->onNativeWindowDestroyed = on_window_lost;
  activity->callbacks->onInputQueueCreated = on_queue;
  activity->callbacks->onInputQueueDestroyed = on_queue_lost;
  activity->callbacks->onPause = on_pause;
  activity->callbacks->onResume = on_resume;
  activity->callbacks->onDestroy = on_destroy;
  if (!start(glue)) {
    log_line(ANDROID_LOG_ERROR, "the program doesn't start");
    ANativeActivity_finish(activity);
    return;
  }
  app->has_reader = pthread_create(&app->reader, NULL, read_output, app) == 0;
  app->has_logger = pthread_create(&app->logger, NULL, read_errors, app) == 0;
}
