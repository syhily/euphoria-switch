#include <SDL2/SDL.h>
#include <stdint.h>
#include <stddef.h>

typedef struct {
    SDL_Window *window;
    SDL_Renderer *renderer;
    SDL_Texture *texture;
    SDL_GameController *controller;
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
    if (value > -8000 && value < 8000) {
        return 0;
    }
    event->kind = axis;
    event->code = 0;
    event->value = 0;
    event->x = value < 0 ? (float)value / 32768.0f : (float)value / 32767.0f;
    event->y = 0.0f;
    return 1;
}

int yu_sdl_new(int width, int height, void **out) {
    *out = NULL;
    if (SDL_Init(SDL_INIT_VIDEO | SDL_INIT_GAMECONTROLLER | SDL_INIT_JOYSTICK | SDL_INIT_EVENTS) != 0) {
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
    ctx->controller = SDL_GameControllerOpen(0);
    SDL_ShowCursor(SDL_DISABLE);
    *out = ctx;
    return 0;
}

void yu_sdl_destroy(void *opaque) {
    YuSdlContext *ctx = opaque;
    if (!ctx) {
        return;
    }
    if (ctx->controller) {
        SDL_GameControllerClose(ctx->controller);
    }
    if (ctx->texture) {
        SDL_DestroyTexture(ctx->texture);
    }
    if (ctx->renderer) {
        SDL_DestroyRenderer(ctx->renderer);
    }
    if (ctx->window) {
        SDL_DestroyWindow(ctx->window);
    }
    SDL_free(ctx);
    SDL_Quit();
}

int yu_sdl_present(void *opaque, const uint8_t *rgba, size_t len) {
    YuSdlContext *ctx = opaque;
    const size_t expected = (size_t)ctx->width * (size_t)ctx->height * 4;
    if (len != expected) {
        return -1;
    }
    if (SDL_UpdateTexture(ctx->texture, NULL, rgba, ctx->width * 4) != 0) {
        return -2;
    }
    if (SDL_RenderClear(ctx->renderer) != 0) {
        return -3;
    }
    if (SDL_RenderCopy(ctx->renderer, ctx->texture, NULL, NULL) != 0) {
        return -4;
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
        case SDL_CONTROLLERBUTTONDOWN:
        case SDL_CONTROLLERBUTTONUP: {
            const uint8_t pressed = event.type == SDL_CONTROLLERBUTTONDOWN;
            const uint8_t button = event.cbutton.button;
            if (button <= SDL_CONTROLLER_BUTTON_DPAD_RIGHT) {
                static const uint8_t codes[] = {1, 2, 3, 4, 6, 0, 5, 0, 0, 11, 12, 7, 8, 9, 10};
                count += yu_button(&events[count], codes[button], pressed);
            }
            break;
        }
        case SDL_CONTROLLERAXISMOTION:
            if (event.caxis.axis == SDL_CONTROLLER_AXIS_LEFTX) {
                count += yu_axis(&events[count], 3, event.caxis.value);
            } else if (event.caxis.axis == SDL_CONTROLLER_AXIS_LEFTY) {
                count += yu_axis(&events[count], 4, event.caxis.value);
            }
            break;
        case SDL_KEYDOWN:
        case SDL_KEYUP: {
            const uint8_t pressed = event.type == SDL_KEYDOWN;
            switch (event.key.keysym.sym) {
            case SDLK_RETURN: case SDLK_SPACE: count += yu_button(&events[count], 13, pressed); break;
            case SDLK_ESCAPE: count += yu_button(&events[count], 14, pressed); break;
            case SDLK_UP: count += yu_button(&events[count], 7, pressed); break;
            case SDLK_DOWN: count += yu_button(&events[count], 8, pressed); break;
            case SDLK_LEFT: count += yu_button(&events[count], 9, pressed); break;
            case SDLK_RIGHT: count += yu_button(&events[count], 10, pressed); break;
            default: break;
            }
            break;
        }
        case SDL_MOUSEMOTION: {
            float x = (float)event.motion.x / 1279.0f;
            float y = (float)event.motion.y / 719.0f;
            if (x < 0.0f) x = 0.0f;
            if (y < 0.0f) y = 0.0f;
            if (x > 1.0f) x = 1.0f;
            if (y > 1.0f) y = 1.0f;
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
        case SDL_FINGERUP:
            count += yu_cursor(&events[count], event.tfinger.x, event.tfinger.y);
            count += yu_button(&events[count], 13, event.type != SDL_FINGERUP);
            break;
        default:
            break;
        }
    }
    return count;
}

const char *yu_sdl_error(void) {
    return SDL_GetError();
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
