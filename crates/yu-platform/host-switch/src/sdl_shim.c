#include <SDL2/SDL.h>
#include <SDL2/SDL_image.h>
#include <stdint.h>
#include <stddef.h>

typedef struct {
    SDL_Window *window;
    SDL_Renderer *renderer;
    SDL_Texture *texture;
    SDL_Texture *pointer;
    SDL_GameController *controllers[8];
    int controller_count;
    SDL_Thread *loading_thread;
    SDL_atomic_t loading_stop;
    SDL_Texture *loading_icon;
    SDL_Texture *loading_text;
    int loading_text_width;
    int loading_text_height;
    SDL_Rect viewport;
    int output_width;
    int output_height;
    int width;
    int height;
} YuSdlContext;

typedef struct {
    uint8_t kind;
    uint8_t code;
    uint8_t value;
    uint8_t padding;
    float x;
    float y;
} YuEvent;

static int yu_button(YuEvent *event, uint8_t code, uint8_t value) {
    event->kind = 1;
    event->code = code;
    event->value = value;
    event->x = 0.0f;
    event->y = 0.0f;
    return 1;
}

static int yu_cursor(YuEvent *event, float x, float y) {
    event->kind = 2;
    event->code = 0;
    event->value = 0;
    event->x = x;
    event->y = y;
    return 1;
}

static int yu_axis(YuEvent *event, uint8_t axis, Sint16 value) {
    event->kind = axis;
    event->code = 0;
    event->value = 0;
    event->x = value > -8000 && value < 8000
        ? 0.0f
        : value < 0 ? (float)value / 32768.0f : (float)value / 32767.0f;
    event->y = 0.0f;
    return 1;
}

static void yu_controller_added(YuSdlContext *ctx, int index) {
    if (ctx->controller_count >= 8) return;
    SDL_GameController *controller = SDL_GameControllerOpen(index);
    if (controller) {
        ctx->controllers[ctx->controller_count++] = controller;
    }
}

static void yu_controller_removed(YuSdlContext *ctx, int index) {
    for (int i = 0; i < ctx->controller_count; ++i) {
        if (SDL_GameControllerGetAttached(ctx->controllers[i])) continue;
        SDL_GameControllerClose(ctx->controllers[i]);
        ctx->controllers[i] = ctx->controllers[--ctx->controller_count];
        ctx->controllers[ctx->controller_count] = NULL;
        return;
    }
    (void)index;
}

static float yu_map_coordinate(float value, int start, int size) {
    if (size <= 0) return 0.0f;
    float mapped = (value - (float)start) / (float)size;
    if (mapped < 0.0f) return 0.0f;
    if (mapped > 1.0f) return 1.0f;
    return mapped;
}

static float yu_edge_distance2(float px, float py, float ax, float ay, float bx, float by) {
    float dx = bx - ax;
    float dy = by - ay;
    float length2 = dx * dx + dy * dy;
    float t = length2 > 0.0f ? ((px - ax) * dx + (py - ay) * dy) / length2 : 0.0f;
    if (t < 0.0f) t = 0.0f;
    if (t > 1.0f) t = 1.0f;
    float ex = px - (ax + t * dx);
    float ey = py - (ay + t * dy);
    return ex * ex + ey * ey;
}

static SDL_Texture *yu_create_pointer(SDL_Renderer *renderer) {
    static const float points[][2] = {
        {1, 1}, {1, 20}, {7, 16}, {11, 23}, {15, 21}, {11, 13}, {19, 12}
    };
    const int count = (int)(sizeof(points) / sizeof(points[0]));
    uint8_t pixels[24 * 24 * 4] = {0};
    for (int y = 0; y < 24; ++y) {
        for (int x = 0; x < 24; ++x) {
            float px = (float)x + 0.5f;
            float py = (float)y + 0.5f;
            int inside = 0;
            float edge = 10000.0f;
            for (int i = 0, j = count - 1; i < count; j = i++) {
                float ax = points[j][0];
                float ay = points[j][1];
                float bx = points[i][0];
                float by = points[i][1];
                if ((ay > py) != (by > py) && px < (bx - ax) * (py - ay) / (by - ay) + ax) {
                    inside = !inside;
                }
                float distance = yu_edge_distance2(px, py, ax, ay, bx, by);
                if (distance < edge) edge = distance;
            }
            if (!inside && edge > 1.0f) continue;
            size_t index = ((size_t)y * 24 + (size_t)x) * 4;
            uint8_t shade = edge <= 1.0f ? 24 : 248;
            pixels[index] = shade;
            pixels[index + 1] = shade;
            pixels[index + 2] = shade;
            pixels[index + 3] = 255;
        }
    }
    SDL_Texture *texture = SDL_CreateTexture(renderer, SDL_PIXELFORMAT_RGBA32,
                                             SDL_TEXTUREACCESS_STATIC, 24, 24);
    if (!texture) return NULL;
    if (SDL_UpdateTexture(texture, NULL, pixels, 24 * 4) != 0) {
        SDL_DestroyTexture(texture);
        return NULL;
    }
    SDL_SetTextureBlendMode(texture, SDL_BLENDMODE_BLEND);
    return texture;
}

static int yu_loading_main(void *opaque) {
    YuSdlContext *ctx = opaque;
    while (SDL_AtomicGet(&ctx->loading_stop) == 0) {
        Uint32 ticks = SDL_GetTicks();
        Uint32 phase = ticks % 1000;
        Uint8 alpha = phase < 500 ? 140 + phase * 115 / 500 : 255 - (phase - 500) * 115 / 500;
        SDL_SetRenderDrawColor(ctx->renderer, 8, 6, 12, 255);
        SDL_RenderClear(ctx->renderer);
        SDL_SetTextureAlphaMod(ctx->loading_icon, alpha);
        int output_width = 0;
        int output_height = 0;
        SDL_GetRendererOutputSize(ctx->renderer, &output_width, &output_height);
        SDL_Rect icon = {output_width - 128, output_height - 128, 96, 96};
        SDL_RenderCopy(ctx->renderer, ctx->loading_icon, NULL, &icon);
        SDL_Rect text = {
            icon.x - 40 - ctx->loading_text_width,
            icon.y + (96 - ctx->loading_text_height) / 2,
            ctx->loading_text_width,
            ctx->loading_text_height
        };
        SDL_RenderCopy(ctx->renderer, ctx->loading_text, NULL, &text);
        for (int i = 0; i < 3; ++i) {
            Uint8 shade = (ticks / 300 + i) % 3 == 0 ? 242 : 80;
            SDL_SetRenderDrawColor(ctx->renderer, shade, shade == 242 ? 222 : shade, shade == 242 ? 192 : shade, 255);
            SDL_Rect dot = {text.x + ctx->loading_text_width + 6 + i * 9, text.y + 20, 4, 4};
            SDL_RenderFillRect(ctx->renderer, &dot);
        }
        SDL_RenderPresent(ctx->renderer);
        SDL_Delay(33);
    }
    return 0;
}

void yu_sdl_stop_loading(void *opaque) {
    YuSdlContext *ctx = opaque;
    if (ctx->loading_thread) {
        SDL_AtomicSet(&ctx->loading_stop, 1);
        SDL_WaitThread(ctx->loading_thread, NULL);
        ctx->loading_thread = NULL;
    }
    if (ctx->loading_icon) {
        SDL_DestroyTexture(ctx->loading_icon);
        ctx->loading_icon = NULL;
    }
    if (ctx->loading_text) {
        SDL_DestroyTexture(ctx->loading_text);
        ctx->loading_text = NULL;
    }
}

int yu_sdl_start_loading(void *opaque, const uint8_t *icon, size_t icon_len,
                         const uint8_t *text, size_t text_len, int text_width, int text_height) {
    YuSdlContext *ctx = opaque;
    if (ctx->loading_thread) return 0;
    SDL_RWops *icon_rw = SDL_RWFromConstMem(icon, (int)icon_len);
    SDL_RWops *text_rw = SDL_RWFromConstMem(text, (int)text_len);
    if (!icon_rw || !text_rw) {
        if (icon_rw) SDL_RWclose(icon_rw);
        if (text_rw) SDL_RWclose(text_rw);
        return -1;
    }
    ctx->loading_icon = IMG_LoadTexture_RW(ctx->renderer, icon_rw, 1);
    ctx->loading_text = IMG_LoadTexture_RW(ctx->renderer, text_rw, 1);
    if (!ctx->loading_icon || !ctx->loading_text) {
        yu_sdl_stop_loading(ctx);
        return -2;
    }
    SDL_SetTextureBlendMode(ctx->loading_icon, SDL_BLENDMODE_BLEND);
    SDL_SetTextureBlendMode(ctx->loading_text, SDL_BLENDMODE_BLEND);
    ctx->loading_text_width = text_width;
    ctx->loading_text_height = text_height;
    SDL_AtomicSet(&ctx->loading_stop, 0);
    ctx->loading_thread = SDL_CreateThread(yu_loading_main, "yu-loading", ctx);
    if (!ctx->loading_thread) {
        yu_sdl_stop_loading(ctx);
        return -3;
    }
    return 0;
}

int yu_sdl_new(int width, int height, void **out) {
    *out = NULL;
    if (SDL_Init(SDL_INIT_VIDEO | SDL_INIT_GAMECONTROLLER | SDL_INIT_JOYSTICK | SDL_INIT_EVENTS | SDL_INIT_AUDIO) != 0) {
        return -1;
    }
    YuSdlContext *ctx = SDL_calloc(1, sizeof(*ctx));
    if (!ctx) {
        return -2;
    }
    ctx->width = width;
    ctx->height = height;
    SDL_SetHint(SDL_HINT_RENDER_SCALE_QUALITY, "linear");
    ctx->window = SDL_CreateWindow("euphoria-switch", 0, 0, 1280, 720,
                                   SDL_WINDOW_FULLSCREEN_DESKTOP | SDL_WINDOW_OPENGL);
    if (!ctx->window) {
        return -3;
    }
    ctx->renderer = SDL_CreateRenderer(ctx->window, -1,
                                       SDL_RENDERER_ACCELERATED | SDL_RENDERER_PRESENTVSYNC);
    if (!ctx->renderer) {
        SDL_DestroyWindow(ctx->window);
        ctx->window = SDL_CreateWindow("euphoria-switch", 0, 0, 1280, 720,
                                       SDL_WINDOW_FULLSCREEN_DESKTOP);
        if (!ctx->window) {
            return -3;
        }
        ctx->renderer = SDL_CreateRenderer(ctx->window, -1, SDL_RENDERER_SOFTWARE);
    }
    if (!ctx->renderer) {
        return -4;
    }
    ctx->texture = SDL_CreateTexture(ctx->renderer, SDL_PIXELFORMAT_RGBA32, SDL_TEXTUREACCESS_STREAMING, width, height);
    if (!ctx->texture) {
        return -5;
    }
    SDL_SetTextureBlendMode(ctx->texture, SDL_BLENDMODE_NONE);
    SDL_GetRendererOutputSize(ctx->renderer, &ctx->output_width, &ctx->output_height);
    ctx->viewport = (SDL_Rect){0, 0, ctx->output_width, ctx->output_height};
    ctx->pointer = yu_create_pointer(ctx->renderer);
    if (!ctx->pointer) {
        return -6;
    }
    int controllers = SDL_NumJoysticks();
    for (int i = 0; i < controllers; ++i) {
        yu_controller_added(ctx, i);
    }
    SDL_ShowCursor(SDL_DISABLE);
    *out = ctx;
    return 0;
}

void yu_sdl_release_video(void *opaque) {
    YuSdlContext *ctx = opaque;
    if (!ctx) return;
    yu_sdl_stop_loading(ctx);
    if (ctx->pointer) {
        SDL_DestroyTexture(ctx->pointer);
        ctx->pointer = NULL;
    }
    if (ctx->texture) {
        SDL_DestroyTexture(ctx->texture);
        ctx->texture = NULL;
    }
    if (ctx->renderer) {
        SDL_DestroyRenderer(ctx->renderer);
        ctx->renderer = NULL;
    }
    if (ctx->window) {
        SDL_DestroyWindow(ctx->window);
        ctx->window = NULL;
    }
    ctx->output_width = 1280;
    ctx->output_height = 720;
    ctx->viewport = (SDL_Rect){160, 0, 960, 720};
    SDL_QuitSubSystem(SDL_INIT_VIDEO);
}

void yu_sdl_destroy(void *opaque) {
    YuSdlContext *ctx = opaque;
    if (!ctx) {
        return;
    }
    yu_sdl_release_video(ctx);
    for (int i = 0; i < ctx->controller_count; ++i) {
        SDL_GameControllerClose(ctx->controllers[i]);
    }
    SDL_free(ctx);
    SDL_Quit();
}

int yu_sdl_present(void *opaque, const uint8_t *rgba, size_t len, float pointer_x, float pointer_y) {
    YuSdlContext *ctx = opaque;
    const size_t expected = (size_t)ctx->width * (size_t)ctx->height * 4;
    if (len != expected) {
        return -1;
    }
    if (SDL_UpdateTexture(ctx->texture, NULL, rgba, ctx->width * 4) != 0) {
        return -2;
    }
    SDL_GetRendererOutputSize(ctx->renderer, &ctx->output_width, &ctx->output_height);
    if (ctx->output_width <= 0 || ctx->output_height <= 0) {
        ctx->output_width = ctx->width;
        ctx->output_height = ctx->height;
    }
    if (ctx->output_width * ctx->height > ctx->output_height * ctx->width) {
        ctx->viewport.w = ctx->output_height * ctx->width / ctx->height;
        ctx->viewport.h = ctx->output_height;
    } else {
        ctx->viewport.w = ctx->output_width;
        ctx->viewport.h = ctx->output_width * ctx->height / ctx->width;
    }
    ctx->viewport.x = (ctx->output_width - ctx->viewport.w) / 2;
    ctx->viewport.y = (ctx->output_height - ctx->viewport.h) / 2;
    SDL_SetRenderDrawColor(ctx->renderer, 0, 0, 0, 255);
    if (SDL_RenderClear(ctx->renderer) != 0) {
        return -3;
    }
    if (SDL_RenderCopy(ctx->renderer, ctx->texture, NULL, &ctx->viewport) != 0) {
        return -4;
    }
    float px = ctx->viewport.x + pointer_x * ctx->viewport.w;
    float py = ctx->viewport.y + pointer_y * ctx->viewport.h;
    if (px > ctx->output_width - 40) px = (float)(ctx->output_width - 40);
    if (py > ctx->output_height - 40) py = (float)(ctx->output_height - 40);
    SDL_Rect destination = {(int)px, (int)py, 40, 40};
    if (SDL_RenderCopy(ctx->renderer, ctx->pointer, NULL, &destination) != 0) {
        return -5;
    }
    SDL_RenderPresent(ctx->renderer);
    return 0;
}

size_t yu_sdl_poll(void *opaque, YuEvent *events, size_t capacity) {
    (void)opaque;
    size_t count = 0;
    SDL_Event event;
    while (count < capacity && SDL_PollEvent(&event)) {
        events[count] = (YuEvent){0};
        switch (event.type) {
        case SDL_QUIT:
            events[count].kind = 0;
            ++count;
            break;
        case SDL_CONTROLLERDEVICEADDED:
            yu_controller_added(opaque, event.cdevice.which);
            break;
        case SDL_CONTROLLERDEVICEREMOVED:
            yu_controller_removed(opaque, event.cdevice.which);
            break;
        case SDL_CONTROLLERBUTTONDOWN:
        case SDL_CONTROLLERBUTTONUP: {
            const uint8_t pressed = event.type == SDL_CONTROLLERBUTTONDOWN;
            const uint8_t button = event.cbutton.button;
            if (button <= SDL_CONTROLLER_BUTTON_DPAD_RIGHT) {
                static const uint8_t codes[] = {1, 2, 3, 4, 6, 0, 5, 0, 0, 0, 15, 7, 8, 9, 10};
                count += yu_button(&events[count], codes[button], pressed);
            }
            break;
        }
        case SDL_CONTROLLERAXISMOTION:
            if (event.caxis.axis == SDL_CONTROLLER_AXIS_LEFTX) {
                count += yu_axis(&events[count], 5, event.caxis.value);
            } else if (event.caxis.axis == SDL_CONTROLLER_AXIS_LEFTY) {
                count += yu_axis(&events[count], 6, event.caxis.value);
            } else if (event.caxis.axis == SDL_CONTROLLER_AXIS_RIGHTY) {
                count += yu_axis(&events[count], 7, event.caxis.value);
            }
            break;
        case SDL_KEYDOWN:
        case SDL_KEYUP: {
            const uint8_t pressed = event.type == SDL_KEYDOWN;
            switch (event.key.keysym.sym) {
            case SDLK_RETURN: case SDLK_SPACE: count += yu_button(&events[count], 13, pressed); break;
            case SDLK_ESCAPE: count += yu_button(&events[count], 14, pressed); break;
            case SDLK_LCTRL: case SDLK_RCTRL: count += yu_button(&events[count], 15, pressed); break;
            case SDLK_UP: count += yu_button(&events[count], 7, pressed); break;
            case SDLK_DOWN: count += yu_button(&events[count], 8, pressed); break;
            case SDLK_LEFT: count += yu_button(&events[count], 9, pressed); break;
            case SDLK_RIGHT: count += yu_button(&events[count], 10, pressed); break;
            default: break;
            }
            break;
        }
        case SDL_MOUSEMOTION: {
            YuSdlContext *ctx = opaque;
            float x = yu_map_coordinate((float)event.motion.x, ctx->viewport.x, ctx->viewport.w);
            float y = yu_map_coordinate((float)event.motion.y, ctx->viewport.y, ctx->viewport.h);
            count += yu_cursor(&events[count], x, y);
            break;
        }
        case SDL_MOUSEBUTTONDOWN:
        case SDL_MOUSEBUTTONUP:
            if (event.button.button == SDL_BUTTON_LEFT || event.button.button == SDL_BUTTON_RIGHT) {
                count += yu_button(&events[count], event.button.button == SDL_BUTTON_LEFT ? 13 : 14,
                                   event.type == SDL_MOUSEBUTTONDOWN);
            }
            break;
        case SDL_FINGERDOWN:
        case SDL_FINGERMOTION:
        case SDL_FINGERUP: {
            YuSdlContext *ctx = opaque;
            float x = yu_map_coordinate(event.tfinger.x * ctx->output_width,
                                        ctx->viewport.x, ctx->viewport.w);
            float y = yu_map_coordinate(event.tfinger.y * ctx->output_height,
                                        ctx->viewport.y, ctx->viewport.h);
            count += yu_cursor(&events[count], x, y);
            count += yu_button(&events[count], 13, event.type != SDL_FINGERUP);
            break;
        }
        default:
            break;
        }
    }
    return count;
}

const char *yu_sdl_error(void) {
    return SDL_GetError();
}

int yu_sdl_audio_open(SDL_AudioDeviceID *out) {
    SDL_AudioSpec desired;
    SDL_AudioSpec obtained;
    SDL_memset(&desired, 0, sizeof(desired));
    SDL_memset(&obtained, 0, sizeof(obtained));
    desired.freq = 48000;
    desired.format = AUDIO_F32SYS;
    desired.channels = 2;
    desired.samples = 1024;
    SDL_AudioDeviceID device = SDL_OpenAudioDevice(NULL, 0, &desired, &obtained, 0);
    if (device == 0) return -1;
    if (obtained.freq != 48000 || obtained.format != AUDIO_F32SYS || obtained.channels != 2) {
        SDL_CloseAudioDevice(device);
        return -2;
    }
    SDL_PauseAudioDevice(device, 0);
    *out = device;
    return 0;
}

void yu_sdl_audio_close(SDL_AudioDeviceID device) {
    SDL_CloseAudioDevice(device);
}

int yu_sdl_audio_queue(SDL_AudioDeviceID device, const float *samples, size_t bytes) {
    return SDL_QueueAudio(device, samples, (Uint32)bytes);
}

void yu_sdl_audio_clear(SDL_AudioDeviceID device) {
    SDL_ClearQueuedAudio(device);
}

Uint32 yu_sdl_audio_queued(SDL_AudioDeviceID device) {
    return SDL_GetQueuedAudioSize(device);
}

const char *yu_sdl_renderer_name(void *opaque) {
    YuSdlContext *ctx = opaque;
    SDL_RendererInfo info;
    if (SDL_GetRendererInfo(ctx->renderer, &info) != 0) {
        return "unknown";
    }
    return info.name;
}

void yu_sdl_show_error(const char *message) {
    SDL_Init(SDL_INIT_VIDEO);
    SDL_ShowSimpleMessageBox(SDL_MESSAGEBOX_ERROR, "euphoria-switch", message, NULL);
}
