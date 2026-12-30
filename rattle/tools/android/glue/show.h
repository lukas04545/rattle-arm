// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

// Starts a command-line program as a process of its own with pipes for its standard input and output, and
// shows what it writes in a window. ../README.md describes the two formats, text and frames, and the events
// that a program with frames reads. glue.c and screen.c each give it a window and input.

#pragma once
#include "android.h"
#include "font.h"

#define TAG "rattle"
#define READY "\001RATTLE-READY\n"
#define FRAME_MAGIC 0x31465452u  // "RTF1"
#define MAX_SIDE 8192
#define TEXT_ROWS 512
#define TEXT_COLUMNS 256

enum { EVENT_SIZE = 1, EVENT_DOWN, EVENT_MOVE, EVENT_UP, EVENT_KEY_DOWN, EVENT_KEY_UP, EVENT_PAUSE, EVENT_RESUME };

typedef struct { uint32_t kind; int32_t a, b, c; } Event;

typedef struct App {
  void (*finish)(struct App *);  // called when a program with frames ends, on the reader's thread
  void (*ready)(struct App *);   // if this isn't null, called when the program's output starts with READY
  uint32_t user;                 // whom the program runs as, or 0 for this process's own user
  int keeps_errors;              // the program has this process's standard error, and not Android's log
  pthread_t reader, logger;
  int has_reader, has_logger;
  int child, input, output, errors, status;
  uint32_t fingers;  // those whose touches the program gets

  // The rest is shared with the reader's thread.
  pthread_mutex_t lock;
  ANativeWindow *window;
  int32_t window_width, window_height;
  int is_closing;

  uint8_t *pixels;  // the last frame, or null while the program writes text
  int32_t width, height;

  char text[TEXT_ROWS][TEXT_COLUMNS];
  int row, column;  // where the next character goes. Rows are kept in a ring.
  int columns;      // how many fit the window
} App;

static void log_line(int priority, const char *line) { __android_log_write(priority, TAG, line); }

// ---- Drawing. The caller holds the lock.

static void draw_character(ANativeWindow_Buffer *to, int left, int top, int scale, char c) {
  if (c < ' ' || c > '~') c = '?';
  const uint8_t *columns = font[c - ' '];
  for (int x = 0; x < 5 * scale; x++) {
    for (int y = 0; y < 7 * scale; y++) {
      if (!(columns[x / scale] >> (y / scale) & 1)) continue;
      int px = left + x, py = top + y;
      if (px < to->width && py < to->height) ((uint32_t *)to->bits)[(size_t)py * to->stride + px] = 0xffe6e6e6;
    }
  }
}

// How large a pixel of the font is, so that a line has about 48 characters.
static int text_scale(int width) {
  int scale = width / (6 * 48);
  return scale < 1 ? 1 : scale;
}

static void draw_text(App *app, ANativeWindow_Buffer *to) {
  for (int y = 0; y < to->height; y++) {
    uint32_t *line = (uint32_t *)to->bits + (size_t)y * to->stride;
    for (int x = 0; x < to->width; x++) line[x] = 0xff141414;
  }
  int scale = text_scale(to->width), margin = 4 * scale;
  // The top is often behind the status bar or a camera.
  int top = to->height / 16, line_height = 10 * scale;
  int visible = (to->height - top - margin) / line_height;
  if (visible > TEXT_ROWS - 1) visible = TEXT_ROWS - 1;
  int first = app->row - visible + 1;
  if (first < 0) first = 0;
  for (int row = first; row <= app->row; row++) {
    const char *line = app->text[row % TEXT_ROWS];
    for (int x = 0; x < TEXT_COLUMNS && line[x]; x++)
      if (line[x] != ' ') draw_character(to, margin + 6 * scale * x, top + (row - first) * line_height, scale, line[x]);
  }
}

static void draw_frame(App *app, ANativeWindow_Buffer *to) {
  int width = app->width < to->width ? app->width : to->width;
  int height = app->height < to->height ? app->height : to->height;
  for (int y = 0; y < height; y++)
    memcpy((uint32_t *)to->bits + (size_t)y * to->stride, app->pixels + (size_t)y * app->width * 4, (size_t)width * 4);
}

static void draw(App *app) {
  if (!app->window) return;
  // Android scales a frame to the window. Zeros stand for the window's own size.
  int has_frame = app->pixels != NULL;
  ANativeWindow_setBuffersGeometry(app->window, has_frame ? app->width : 0, has_frame ? app->height : 0,
                                   WINDOW_FORMAT_RGBX_8888);
  ANativeWindow_Buffer buffer;
  if (ANativeWindow_lock(app->window, &buffer, NULL) != 0) return;
  if (has_frame) draw_frame(app, &buffer);
  else draw_text(app, &buffer);
  ANativeWindow_unlockAndPost(app->window);
}

// ---- Text

static void new_line(App *app) {
  app->row++;
  app->column = 0;
  memset(app->text[app->row % TEXT_ROWS], 0, TEXT_COLUMNS);
}

static void add_text(App *app, const uint8_t *bytes, size_t count) {
  for (size_t i = 0; i < count; i++) {
    uint8_t c = bytes[i];
    if (c == '\n') { new_line(app); continue; }
    if (c == '\r') { app->column = 0; continue; }
    if (c == '\t') c = ' ';
    if (c >= 0x80 && c < 0xc0) continue;  // the rest of a character that the font lacks
    if (app->column >= app->columns) new_line(app);
    app->text[app->row % TEXT_ROWS][app->column++] = c < ' ' ? '?' : (char)c;
  }
}

// ---- The program's output

static int read_all(int from, void *to, size_t count) {
  for (size_t done = 0; done < count;) {
    ssize_t n = read(from, (uint8_t *)to + done, count - done);
    if (n <= 0) return 0;
    done += (size_t)n;
  }
  return 1;
}

// Reads frames until the output ends, or has something else. The first magic number is read already.
static void read_frames(App *app) {
  for (;;) {
    int32_t size[2];
    if (!read_all(app->output, size, sizeof size)) return;
    if (size[0] < 1 || size[1] < 1 || size[0] > MAX_SIDE || size[1] > MAX_SIDE) {
      log_line(ANDROID_LOG_ERROR, "a frame's size is out of range");
      return;
    }
    size_t bytes = (size_t)size[0] * (size_t)size[1] * 4;
    uint8_t *next = malloc(bytes);
    if (!next) { log_line(ANDROID_LOG_ERROR, "no memory for a frame"); return; }
    if (!read_all(app->output, next, bytes)) { free(next); return; }

    pthread_mutex_lock(&app->lock);
    uint8_t *old = app->pixels;
    app->pixels = next;
    app->width = size[0];
    app->height = size[1];
    draw(app);
    pthread_mutex_unlock(&app->lock);
    free(old);

    uint32_t magic;
    if (!read_all(app->output, &magic, sizeof magic)) return;
    if (magic != FRAME_MAGIC) { log_line(ANDROID_LOG_ERROR, "a frame has no header"); return; }
  }
}

static void *read_output(void *data) {
  App *app = data;
  uint8_t bytes[4096];
  uint32_t magic = 0;
  // A program is of one kind, which its first four bytes tell.
  size_t start = 0;
  int is_frame = 0;
  while (start < 4) {
    ssize_t n = read(app->output, (uint8_t *)&magic + start, 1);
    if (n <= 0) break;
    start++;
    uint32_t wanted = FRAME_MAGIC;
    if (((uint8_t *)&magic)[start - 1] != ((uint8_t *)&wanted)[start - 1]) break;
    is_frame = start == 4;
  }
  if (is_frame) {
    read_frames(app);
  } else {
    if (app->ready && start && *(uint8_t *)&magic == READY[0]) { app->ready(app); return NULL; }
    pthread_mutex_lock(&app->lock);
    add_text(app, (uint8_t *)&magic, start);
    pthread_mutex_unlock(&app->lock);
    for (;;) {
      ssize_t n = read(app->output, bytes, sizeof bytes);
      if (n <= 0) break;
      pthread_mutex_lock(&app->lock);
      add_text(app, bytes, (size_t)n);
      draw(app);
      pthread_mutex_unlock(&app->lock);
    }
  }

  int status = 0;
  waitpid(app->child, &status, 0);
  char line[64];
  int code = status >> 8 & 255, stopped_by = status & 127;
  if (stopped_by) snprintf(line, sizeof line, "[stopped by signal %d]", stopped_by);
  else snprintf(line, sizeof line, "[ended with status %d]", code);
  log_line(stopped_by || code ? ANDROID_LOG_ERROR : ANDROID_LOG_INFO, line);

  app->status = stopped_by ? 128 + stopped_by : code;

  pthread_mutex_lock(&app->lock);
  app->child = 0;
  int finish = is_frame && !app->is_closing;
  if (!is_frame) {
    // Text stays on the screen, to be read.
    if (app->column) new_line(app);
    add_text(app, (uint8_t *)line, strlen(line));
    draw(app);
  }
  pthread_mutex_unlock(&app->lock);
  if (finish) app->finish(app);
  return NULL;
}

// Copies the program's standard error to Android's log, a line at a time.
static void *read_errors(void *data) {
  App *app = data;
  char line[1024];
  size_t used = 0;
  char c;
  while (read(app->errors, &c, 1) == 1) {
    if (c == '\n' || used == sizeof line - 1) {
      line[used] = 0;
      log_line(ANDROID_LOG_ERROR, line);
      used = 0;
    }
    if (c != '\n') line[used++] = c;
  }
  if (used) { line[used] = 0; log_line(ANDROID_LOG_ERROR, line); }
  return NULL;
}

// ---- Starting the program

// The program runs in `folder`, unless that is null.
static int start_program(App *app, char **arguments, const char *folder) {
  int in[2], out[2], err[2];
  if (pipe2(in, O_CLOEXEC) || pipe2(out, O_CLOEXEC) || pipe2(err, O_CLOEXEC)) return 0;
  int child = fork();
  if (child < 0) return 0;
  if (child == 0) {
    // Only calls that are safe between a fork and an exec.
    if (app->user && (setgroups(0, NULL) || setgid(app->user) || setuid(app->user))) _exit(125);
    prctl(PR_SET_PDEATHSIG, SIGKILL);  // after setuid, which clears it
    if (folder) chdir(folder);
    if (dup2(in[0], 0) < 0 || dup2(out[1], 1) < 0 || (!app->keeps_errors && dup2(err[1], 2) < 0)) _exit(126);
    execve(arguments[0], arguments, environ);
    _exit(127);
  }
  close(in[0]);
  close(out[1]);
  close(err[1]);
  app->child = child;
  app->input = in[1];
  app->output = out[0];
  app->errors = err[0];
  // A program that reads no events must not make the app hang, so those that don't fit are dropped.
  fcntl(app->input, F_SETFL, O_NONBLOCK);
  return 1;
}

static void send(App *app, uint32_t kind, int32_t a, int32_t b, int32_t c) {
  // A write this short is whole or not at all. If the program is gone it fails, since Android's runtime
  // ignores SIGPIPE.
  Event event = {kind, a, b, c};
  if (app->input >= 0) (void)!write(app->input, &event, sizeof event);
}

static void send_position(App *app, uint32_t kind, float x, float y, int32_t pointer) {
  // Positions are in the frame's own pixels. A touch that starts before the first frame has none, so the
  // program doesn't get any of it.
  uint32_t finger = 1u << (pointer & 31);
  pthread_mutex_lock(&app->lock);
  int has_frame = app->pixels && app->window_width > 0 && app->window_height > 0;
  if (has_frame) {
    x = x * (float)app->width / (float)app->window_width;
    y = y * (float)app->height / (float)app->window_height;
    if (kind == EVENT_DOWN) app->fingers |= finger;
  }
  int is_known = (app->fingers & finger) != 0;
  if (kind == EVENT_UP) app->fingers &= ~finger;
  pthread_mutex_unlock(&app->lock);
  if (is_known) send(app, kind, (int32_t)x, (int32_t)y, pointer);
}

// Gives the window that there is from now on, or null.
static void set_window(App *app, ANativeWindow *window) {
  int32_t width = 0, height = 0;
  pthread_mutex_lock(&app->lock);
  app->window = window;
  if (window) {
    // The window's own size, and not the last frame's.
    ANativeWindow_setBuffersGeometry(window, 0, 0, WINDOW_FORMAT_RGBX_8888);
    width = app->window_width = ANativeWindow_getWidth(window);
    height = app->window_height = ANativeWindow_getHeight(window);
    int columns = (width - 8 * text_scale(width)) / (6 * text_scale(width));
    app->columns = columns < 1 ? 1 : columns > TEXT_COLUMNS - 1 ? TEXT_COLUMNS - 1 : columns;
    draw(app);
  }
  pthread_mutex_unlock(&app->lock);
  if (window) send(app, EVENT_SIZE, width, height, 0);
}
