// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

// screen [--app USER] PROGRAM [FOLDER]: a runtime for programs of show.h without any Java. It isn't an
// Android app, but a process of root or of adb's shell user. It gets a surface on top of all others straight
// from SurfaceFlinger, Android's compositor, and touches from the kernel. Both are native.
//
// `--app` is for a launcher app that has root, as ../README.md describes: the program then runs as that
// app's user, and the runtime lives on when the app's process ends.

#include "show.h"

// ---- Android's private libraries
//
// No public function makes a surface without a Java window. These are C++ functions, called through C's
// calling convention: an object that C++ returns through memory is a struct here that is too large for
// registers. Transactions are public, and take an ASurfaceControl, which is a SurfaceControl.

typedef struct { void *first, *second, *third, *fourth; } Returned;

static struct {
  void *gui, *binder, *utils;
} libraries;

static void fail(const char *why) {
  log_line(ANDROID_LOG_ERROR, why);
  write(2, "rattle: ", 8);
  write(2, why, strlen(why));
  write(2, "\n", 1);
  _exit(1);
}

static void *find(void *library, const char *name) { return library ? dlsym(library, name) : NULL; }

static void *need(void *library, const char *name) {
  void *found = find(library, name);
  if (!found) {
    char line[256];
    snprintf(line, sizeof line, "this version of Android lacks %s", name);
    fail(line);
  }
  return found;
}

static void *client;  // a SurfaceComposerClient
static void *display;  // the display's IBinder

static void connect_to_compositor(void) {
  libraries.gui = dlopen("libgui.so", RTLD_NOW);
  libraries.binder = dlopen("libbinder.so", RTLD_NOW);
  libraries.utils = dlopen("libutils.so", RTLD_NOW);
  if (!libraries.gui || !libraries.binder || !libraries.utils) fail(dlerror());

  // The compositor calls back when it is done with a buffer.
  Returned (*self)(void) = need(libraries.binder, "_ZN7android12ProcessState4selfEv");
  void (*start_threads)(void *) = need(libraries.binder, "_ZN7android12ProcessState15startThreadPoolEv");
  start_threads(self().first);

  void (*construct)(void *) = need(libraries.gui, "_ZN7android21SurfaceComposerClientC1Ev");
  int (*check)(void *) = need(libraries.gui, "_ZNK7android21SurfaceComposerClient9initCheckEv");
  void (*hold)(void *, void *) = need(libraries.utils, "_ZNK7android7RefBase9incStrongEPKv");
  client = calloc(1, 4096);  // it has about a hundred bytes
  construct(client);
  hold(client, &client);
  if (check(client) != 0) fail("the compositor refuses. Only root and adb's shell user may draw");

  Returned (*ids)(void) = need(libraries.gui, "_ZN7android21SurfaceComposerClient21getPhysicalDisplayIdsEv");
  Returned list = ids();  // a vector of 64-bit numbers
  if (list.first == list.second) fail("there is no display");
  Returned (*token)(uint64_t) = find(libraries.gui, "_ZN7android21SurfaceComposerClient23getPhysicalDisplayTokenENS_17PhysicalDisplayIdE");
  if (!token) token = need(libraries.gui, "_ZN7android21SurfaceComposerClient23getPhysicalDisplayTokenEm");
  display = token(*(uint64_t *)list.first).first;
  if (!display) fail("there is no display");
}

typedef struct { int32_t stack, rotation, width, height; int32_t reserved[12]; } Display;

static Display display_now(void) {
  int (*get)(void **, Display *) = need(
      libraries.gui, "_ZN7android21SurfaceComposerClient15getDisplayStateERKNS_2spINS_7IBinderEEEPNS_2ui12DisplayStateE");
  Display now = {0};
  if (get(&display, &now) != 0 || now.width < 1 || now.height < 1) fail("the display has no size");
  return now;
}

typedef struct { void *control, *surface; ANativeWindow *window; Display display; } Screen;

// A Surface has its ANativeWindow after its other base class, which every ANativeWindow's magic number shows.
static ANativeWindow *window_of(void *surface) {
  for (int i = 0; i < 64; i++) {
    uint32_t *at = (uint32_t *)surface + 2 * i;
    if (*at == 0x5f776e64u) return (ANativeWindow *)at;  // "_wnd"
  }
  return NULL;
}

static Screen open_screen(void) {
  Screen screen = {.display = display_now()};
  uint32_t width = (uint32_t)screen.display.width, height = (uint32_t)screen.display.height;

  void *name = NULL;  // a String8 is one pointer
  void (*name_it)(void *, const char *) = need(libraries.utils, "_ZN7android7String8C1EPKc");
  name_it(&name, "rattle");
  void *metadata[32] = {0};
  void (*metadata_of)(void *) = find(libraries.gui, "_ZN7android3gui13LayerMetadataC1Ev");
  if (!metadata_of) metadata_of = need(libraries.gui, "_ZN7android13LayerMetadataC1Ev");
  metadata_of(metadata);
  void *no_parent = NULL;
  uint32_t hint = 0;

#define CREATE "_ZN7android21SurfaceComposerClient13createSurfaceERKNS_7String8Ejj"
  Returned made;
  void *create = find(libraries.gui, CREATE "ijPNS_14SurfaceControlENS_13LayerMetadataEPj");  // Android 11
  if (create) {
    Returned (*f)(void *, void *, uint32_t, uint32_t, int32_t, uint32_t, void *, void *, uint32_t *) = create;
    made = f(client, &name, width, height, WINDOW_FORMAT_RGBX_8888, 0, NULL, metadata, &hint);
  } else {
    // From Android 12 on, the parent is a reference to a handle.
    create = find(libraries.gui, CREATE "ijRKNS_2spINS_7IBinderEEENS_13LayerMetadataEPj");
    if (!create) create = find(libraries.gui, CREATE "iiRKNS_2spINS_7IBinderEEENS_13LayerMetadataEPj");
    if (!create) create = need(libraries.gui, CREATE "iiRKNS_2spINS_7IBinderEEENS_3gui13LayerMetadataEPj");
    Returned (*f)(void *, void *, uint32_t, uint32_t, int32_t, uint32_t, void **, void *, uint32_t *) = create;
    made = f(client, &name, width, height, WINDOW_FORMAT_RGBX_8888, 0, &no_parent, metadata, &hint);
  }
  screen.control = made.first;
  if (!screen.control) fail("the compositor gives no surface");

  ASurfaceTransaction *change = ASurfaceTransaction_create();
  // Android 13 and later show a surface only on the stack of layers that it names.
  void *stack = find(libraries.gui, "_ZN7android21SurfaceComposerClient11Transaction13setLayerStackERKNS_2spINS_14SurfaceControlEEENS_2ui10LayerStackE");
  if (!stack) stack = find(libraries.gui, "_ZN7android21SurfaceComposerClient11Transaction13setLayerStackERKNS_2spINS_14SurfaceControlEEEj");
  if (stack) ((void *(*)(void *, void **, uint32_t))stack)(change, &screen.control, (uint32_t)screen.display.stack);
  ASurfaceTransaction_setZOrder(change, screen.control, 0x7ffffff0);
  ASurfaceTransaction_setVisibility(change, screen.control, 1);
  ASurfaceTransaction_apply(change);
  ASurfaceTransaction_delete(change);

  Returned (*surface)(void *) = find(libraries.gui, "_ZN7android14SurfaceControl10getSurfaceEv");
  if (!surface) surface = need(libraries.gui, "_ZNK7android14SurfaceControl10getSurfaceEv");
  screen.surface = surface(screen.control).first;
  screen.window = screen.surface ? window_of(screen.surface) : NULL;
  if (!screen.window) fail("the surface has no window");
  return screen;
}

static void close_screen(Screen *screen) {
  ASurfaceTransaction *change = ASurfaceTransaction_create();
  ASurfaceTransaction_setVisibility(change, screen->control, 0);
  ASurfaceTransaction_reparent(change, screen->control, NULL);
  ASurfaceTransaction_apply(change);
  ASurfaceTransaction_delete(change);
  void (*drop)(void *, void *) = need(libraries.utils, "_ZNK7android7RefBase9decStrongEPKv");
  drop(screen->surface, NULL);
  drop(screen->control, NULL);
}

// ---- The kernel's input devices

#define EV_SYN 0
#define EV_KEY 1
#define EV_ABS 3
#define ABS_X 0
#define ABS_Y 1
#define ABS_MT_SLOT 0x2f
#define ABS_MT_POSITION_X 0x35
#define ABS_MT_POSITION_Y 0x36
#define ABS_MT_TRACKING_ID 0x39
#define BTN_TOUCH 0x14a
#define KEY_POWER 116
#define KEY_BACK 158
#define KEY_ESC 1
#define KEY_F24 194
#define DEVICES 32
#define FINGERS 10

typedef struct { int64_t seconds, microseconds; uint16_t type, code; int32_t value; } KernelEvent;
typedef struct { int32_t value, minimum, maximum, fuzz, flat, resolution; } Axis;
typedef struct { int is_down, was_down, has_moved; int32_t x, y; } Finger;

typedef struct {
  int from, is_touch, has_slots, slot, was_dropped;
  Axis x, y;
  Finger fingers[FINGERS];
} Device;

static Device devices[DEVICES];
static struct pollfd waits[DEVICES + 2];
static int device_count;

#define EVIOCGBIT(type, size) (0x80004520ul + (type) + ((unsigned long)(size) << 16))
#define EVIOCGABS(axis) (0x80184540ul + (axis))
#define EVIOCGRAB 0x40044590ul

#define EVIOCGMTSLOTS(size) (0x8000450aul + ((unsigned long)(size) << 16))

static int has_bit(const uint8_t *bits, int n) { return bits[n / 8] >> (n % 8) & 1; }

// Reads where the fingers are. The kernel only reports values that change, so one that is the same as in the
// last touch, maybe before this process started, never comes.
static void read_fingers(Device *device) {
  if (!device->is_touch) return;
  if (!device->has_slots) {
    Axis x = {0}, y = {0};
    ioctl(device->from, EVIOCGABS(ABS_X), &x);
    ioctl(device->from, EVIOCGABS(ABS_Y), &y);
    device->fingers[0].x = x.value, device->fingers[0].y = y.value;
    return;
  }
  Axis slot = {0};
  if (ioctl(device->from, EVIOCGABS(ABS_MT_SLOT), &slot) >= 0) device->slot = slot.value;
  static const uint32_t codes[] = {ABS_MT_POSITION_X, ABS_MT_POSITION_Y, ABS_MT_TRACKING_ID};
  for (int i = 0; i < 3; i++) {
    struct { uint32_t code; int32_t values[FINGERS]; } slots;
    // Slots that the device doesn't have stay as they are here, which is no finger.
    memset(&slots, 255, sizeof slots);
    slots.code = codes[i];
    if (ioctl(device->from, EVIOCGMTSLOTS(sizeof slots), &slots) < 0) continue;
    for (int k = 0; k < FINGERS; k++) {
      Finger *finger = &device->fingers[k];
      if (i == 0) finger->x = slots.values[k];
      if (i == 1) finger->y = slots.values[k];
      if (i == 2) finger->is_down = slots.values[k] >= 0;
    }
  }
}

static void open_devices(void) {
  for (int n = 0; n < 64 && device_count < DEVICES; n++) {
    char path[32];
    snprintf(path, sizeof path, "/dev/input/event%d", n);
    int from = open(path, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
    if (from < 0) continue;
    uint8_t keys[96] = {0}, axes[8] = {0};
    ioctl(from, EVIOCGBIT(EV_KEY, sizeof keys), keys);
    ioctl(from, EVIOCGBIT(EV_ABS, sizeof axes), axes);
    Device *device = &devices[device_count];
    memset(device, 0, sizeof *device);
    device->from = from;
    device->has_slots = has_bit(axes, ABS_MT_POSITION_X) && has_bit(axes, ABS_MT_SLOT);
    device->is_touch = device->has_slots || (has_bit(axes, ABS_X) && has_bit(keys, BTN_TOUCH));
    if (device->is_touch) {
      ioctl(from, EVIOCGABS(device->has_slots ? ABS_MT_POSITION_X : ABS_X), &device->x);
      ioctl(from, EVIOCGABS(device->has_slots ? ABS_MT_POSITION_Y : ABS_Y), &device->y);
      if (device->x.maximum <= device->x.minimum || device->y.maximum <= device->y.minimum) { close(from); continue; }
      // Otherwise touches would also reach what is behind the surface. The power key stays Android's.
      ioctl(from, EVIOCGRAB, 1);
      read_fingers(device);
    }
    waits[device_count].fd = from;
    waits[device_count].events = POLLIN;
    device_count++;
  }
}

// Android's code for a key of the kernel, or 0.
static int32_t android_key(int code) {
  static const struct { uint8_t first, last; const char *to; } rows[] = {
      {2, 11, "\x08\x09\x0a\x0b\x0c\x0d\x0e\x0f\x10\x07"},                 // 1 to 0
      {14, 15, "\x43\x3d"},                                                 // backspace, tab
      {16, 25, "\x2d\x33\x21\x2e\x30\x35\x31\x25\x2b\x2c"},             // Q to P
      {28, 28, "\x42"},                                                     // enter
      {30, 38, "\x1d\x2f\x20\x22\x23\x24\x26\x27\x28"},                 // A to L
      {42, 42, "\x3b"},                                                     // shift
      {44, 50, "\x36\x34\x1f\x32\x1e\x2a\x29"},                         // Z to M
      {57, 57, "\x3e"},                                                     // space
      {103, 103, "\x13"}, {105, 106, "\x15\x16"}, {108, 108, "\x14"},     // arrows
      {114, 115, "\x19\x18"},                                               // volume
  };
  for (size_t i = 0; i < sizeof rows / sizeof *rows; i++)
    if (code >= rows[i].first && code <= rows[i].last) return rows[i].to[code - rows[i].first];
  return 0;
}

// From the panel's coordinates to the screen's, which turns with the device.
static void place(const Device *device, const Finger *finger, const Display *on, float *x, float *y) {
  float across = (float)(finger->x - device->x.minimum) / (float)(device->x.maximum - device->x.minimum + 1);
  float down = (float)(finger->y - device->y.minimum) / (float)(device->y.maximum - device->y.minimum + 1);
  float width = (float)on->width, height = (float)on->height;
  switch (on->rotation & 3) {
    case 0: *x = across * width, *y = down * height; break;
    case 1: *x = down * width, *y = (1 - across) * height; break;
    case 2: *x = (1 - across) * width, *y = (1 - down) * height; break;
    case 3: *x = (1 - down) * width, *y = across * height; break;
  }
}

// A swipe in from the left or right edge, or up from the bottom one, closes the program, since Android's own
// gestures don't get these touches.
static int is_closing_swipe(int finger, uint32_t kind, float x, float y, const Display *on) {
  static struct { int from_side, from_bottom; float x, y; } starts[FINGERS];
  float width = (float)on->width, height = (float)on->height;
  if (kind == EVENT_DOWN) {
    starts[finger].from_side = x < width * 0.03f || x > width * 0.97f;
    starts[finger].from_bottom = y > height * 0.98f;
    starts[finger].x = x, starts[finger].y = y;
    return 0;
  }
  float dx = x - starts[finger].x, dy = y - starts[finger].y;
  if (dx < 0) dx = -dx;
  if (dy < 0) dy = -dy;
  return (starts[finger].from_side && dx > width * 0.2f && dx > dy) ||
         (starts[finger].from_bottom && dy > height * 0.15f && dy > dx);
}

// Sends what changed since the last report. True if the program should close.
static int report(App *app, Device *device, const Display *on) {
  int closes = 0;
  for (int i = 0; i < FINGERS; i++) {
    Finger *finger = &device->fingers[i];
    uint32_t kind = finger->is_down != finger->was_down ? (finger->is_down ? EVENT_DOWN : EVENT_UP)
                    : finger->is_down && finger->has_moved ? EVENT_MOVE : 0;
    finger->was_down = finger->is_down;
    finger->has_moved = 0;
    if (!kind) continue;
    float x, y;
    place(device, finger, on, &x, &y);
    send_position(app, kind, x, y, i);
    closes |= is_closing_swipe(i, kind, x, y, on);
  }
  return closes;
}

static int on_event(App *app, Device *device, const KernelEvent *event, const Display *on) {
  if (event->type == EV_SYN) {
    if (event->code == 3) {  // SYN_DROPPED: events were lost, and those up to the next report are useless
      device->was_dropped = 1;
      return 0;
    }
    if (device->was_dropped) {
      device->was_dropped = 0;
      for (int i = 0; i < FINGERS; i++) device->fingers[i].has_moved = 1;
      read_fingers(device);
    }
    return device->is_touch && event->code == 0 ? report(app, device, on) : 0;
  }
  if (device->was_dropped) return 0;
  if (device->is_touch && event->type == EV_ABS) {
    if (event->code == ABS_MT_SLOT && device->has_slots) device->slot = event->value;
    if (device->slot < 0 || device->slot >= FINGERS) return 0;
    Finger *finger = &device->fingers[device->slot];
    if (event->code == (device->has_slots ? ABS_MT_POSITION_X : ABS_X)) finger->x = event->value, finger->has_moved = 1;
    if (event->code == (device->has_slots ? ABS_MT_POSITION_Y : ABS_Y)) finger->y = event->value, finger->has_moved = 1;
    if (event->code == ABS_MT_TRACKING_ID && device->has_slots) finger->is_down = event->value >= 0;
  }
  if (event->type == EV_KEY) {
    if (device->is_touch && event->code == BTN_TOUCH) {
      if (!device->has_slots) device->fingers[0].is_down = event->value != 0;
      return 0;
    }
    // With the power key the lock screen comes, and it needs the touches.
    if (event->code == KEY_POWER || event->code == KEY_BACK || event->code == KEY_ESC) return event->value == 1;
    int32_t code = android_key(event->code);
    if (code && event->value != 2) send(app, event->value ? EVENT_KEY_DOWN : EVENT_KEY_UP, code, 0, 0);
  }
  return 0;
}

// Android turns the screen off when it sees no input for a while, and it doesn't see the touches. So this
// makes a keyboard with one key that means nothing.
static int open_waker(void) {
  int to = open("/dev/uinput", O_WRONLY | O_NONBLOCK | O_CLOEXEC);
  if (to < 0) return -1;
  struct { uint16_t bus, vendor, product, version; char name[80]; uint32_t effects; } setup = {6, 0, 0, 1, "rattle", 0};
  if (ioctl(to, 0x40045564ul, EV_KEY) || ioctl(to, 0x40045565ul, KEY_F24) || ioctl(to, 0x405c5503ul, &setup) ||
      ioctl(to, 0x5501ul)) {
    close(to);
    return -1;
  }
  return to;
}

static void wake(int to) {
  KernelEvent press[] = {{0, 0, EV_KEY, KEY_F24, 1}, {0}, {0, 0, EV_KEY, KEY_F24, 0}, {0}};
  if (to >= 0) (void)!write(to, press, sizeof press);
}

// ---- The runtime

static int ended[2];  // a pipe that wakes the main thread

static void finish(App *app) {
  (void)app;
  (void)!write(ended[1], "", 1);
}

// Moves this process out of what Android ends together with the launcher app.
static void leave_app(void) {
  int child = fork();
  if (child < 0) fail("no process can be made");
  if (child > 0) {
    // su has to stay until the app knows, since the output goes through it.
    int status = 0;
    waitpid(child, &status, 0);
    _exit(status >> 8 & 255);
  }
  setsid();
  static const char *const groups[] = {"/sys/fs/cgroup/cgroup.procs", "/acct/cgroup.procs", "/dev/cg2_bpf/cgroup.procs"};
  for (int i = 0; i < 3; i++) {
    int to = open(groups[i], O_WRONLY | O_CLOEXEC);
    if (to < 0) continue;
    (void)!write(to, "0", 1);
    close(to);
  }
}

// Tells the launcher app that it can go, and lets go of its pipes.
static void say_ready(void) {
  (void)!write(1, READY, sizeof READY - 1);
  int nothing = open("/dev/null", O_RDWR | O_CLOEXEC);
  for (int i = 0; i < 3 && nothing >= 0; i++) dup2(nothing, i);
}

static int run(int count, char **words) {
  static App app;
  app.finish = finish;
  app.columns = 48;
  app.input = app.output = app.errors = -1;
  int is_app = count > 3 && strcmp(words[1], "--app") == 0;
  if (is_app) {
    app.user = (uint32_t)atoi(words[2]);
    if (getuid() != 0 || app.user < 10000) fail("--app needs root, and the user of an app");
    words += 2, count -= 2;
  }
  if (count < 2) fail("usage: screen [--app USER] PROGRAM [FOLDER]");
  signal(SIGPIPE, SIG_IGN);
  app.keeps_errors = !is_app;
  if (is_app) leave_app();
  if (pipe2(ended, O_CLOEXEC)) fail("no pipe can be made");

  connect_to_compositor();
  Screen screen = open_screen();
  open_devices();
  if (is_app) say_ready();
  char *arguments[] = {words[1], NULL};
  if (!start_program(&app, arguments, count > 2 ? words[2] : NULL)) fail("the program doesn't start");
  set_window(&app, screen.window);
  int waker = open_waker();
  app.has_reader = pthread_create(&app.reader, NULL, read_output, &app) == 0;
  if (is_app) app.has_logger = pthread_create(&app.logger, NULL, read_errors, &app) == 0;

  int waiting = device_count;
  waits[waiting].fd = ended[0], waits[waiting].events = POLLIN, waiting++;
  // The terminal's end of the output closes when it goes away.
  waits[waiting].fd = is_app ? -1 : 1, waits[waiting].events = 0, waiting++;
  int closes = 0;
  for (int ticks = 0; !closes;) {
    int found = poll(waits, (unsigned long)waiting, 1000);
    if (found < 0) continue;
    if (waits[device_count].revents) break;
    if (waits[device_count + 1].revents & (POLLERR | POLLHUP)) closes = 1;
    for (int i = 0; found > 0 && i < device_count && !closes; i++) {
      if (waits[i].revents & (POLLERR | POLLHUP)) waits[i].fd = -1;  // the device is gone
      if (!(waits[i].revents & POLLIN)) continue;
      KernelEvent events[64];
      ssize_t bytes = read(devices[i].from, events, sizeof events);
      for (ssize_t k = 0; k < bytes / (ssize_t)sizeof *events && !closes; k++)
        closes = on_event(&app, &devices[i], &events[k], &screen.display);
    }
    if (found == 0) {
      if (ticks++ % 10 == 0) wake(waker);
      Display now = display_now();
      if (now.width != screen.display.width || now.height != screen.display.height ||
          now.rotation != screen.display.rotation) {
        Screen next = open_screen();
        set_window(&app, next.window);
        close_screen(&screen);
        screen = next;
      }
    }
  }

  pthread_mutex_lock(&app.lock);
  app.is_closing = 1;
  app.window = NULL;
  int was_running = app.child > 0;
  if (was_running) kill(app.child, SIGKILL);
  pthread_mutex_unlock(&app.lock);
  if (app.has_reader) pthread_join(app.reader, NULL);
  close_screen(&screen);
  return was_running ? 0 : app.status;
}

// ---- The start of a process, which the NDK has in a file of its own

static int main(int count, char **words, char **variables) {
  (void)variables;
  int status = run(count, words);
  _exit(status);
}

__attribute__((used)) static void start_c(void *stack) {
  static void *no_functions[4];
  __libc_init(stack, NULL, main, no_functions);
}

#ifdef __aarch64__
__asm__(".globl _start\n_start: mov x29, #0\n mov x0, sp\n bl start_c\n");
#else
__asm__(".globl _start\n_start: xor %ebp, %ebp\n mov %rsp, %rdi\n and $-16, %rsp\n call start_c\n");
#endif
