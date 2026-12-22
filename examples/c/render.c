/* Renders a posed layout of an archive to raw RGBA bytes; `cargo xtask c-example` builds and checks it. */

#include <stdio.h>
#include <stdlib.h>

#include "lytkit.h"

#define WIDTH 400
#define HEIGHT 240

static uint8_t pixels[WIDTH * HEIGHT * 4];

static int check(LytkitStatus status, const char *what) {
    if (status == LYTKIT_OK) {
        return 0;
    }
    const char *detail = lytkit_last_error();
    fprintf(stderr, "%s: %s: %s\n", what, lytkit_status_string(status), detail ? detail : "");
    return 1;
}

static unsigned char *read_file(const char *path, size_t *len) {
    FILE *f = fopen(path, "rb");
    if (!f) {
        return NULL;
    }
    unsigned char *data = NULL;
    size_t size = 0;
    size_t cap = 0;
    for (;;) {
        if (size == cap) {
            cap = cap ? cap * 2 : 65536;
            unsigned char *grown = realloc(data, cap);
            if (!grown) {
                free(data);
                fclose(f);
                return NULL;
            }
            data = grown;
        }
        size_t n = fread(data + size, 1, cap - size, f);
        size += n;
        if (n == 0) {
            break;
        }
    }
    fclose(f);
    *len = size;
    return data;
}

/* Plays the animation for `frames` updates, then draws the stage. */
static int draw(LytkitStage *stage, LytkitLayout layout, const char *animation, unsigned long frames) {
    LytkitAnimation id = 0;
    if (check(lytkit_animation_create(stage, layout, animation, NULL, &id), "animation") ||
        check(lytkit_animation_play(stage, layout, id, LYTKIT_PLAY_ONCE), "play")) {
        return 1;
    }
    for (unsigned long i = 0; i < frames; i++) {
        if (check(lytkit_stage_update(stage, 1.0f), "update")) {
            return 1;
        }
    }
    LytkitLayout ended_layout = 0;
    LytkitAnimation ended = 0;
    while (lytkit_stage_poll_finished(stage, &ended_layout, &ended)) {
        printf("animation %u of layout %u ended\n", (unsigned)ended, (unsigned)ended_layout);
    }

    LytkitRenderOptions options = lytkit_render_options_default();
    options.clear_color.r = 32;
    options.clear_color.g = 64;
    options.clear_color.b = 128;
    return check(lytkit_stage_render(stage, layout, &options, pixels, sizeof pixels, WIDTH, HEIGHT), "render");
}

int main(int argc, char **argv) {
    if (argc != 6) {
        fprintf(stderr, "usage: %s <archive> <layout> <animation> <frames> <out.rgba>\n", argv[0]);
        return 2;
    }
    size_t len = 0;
    unsigned char *data = read_file(argv[1], &len);
    if (!data) {
        fprintf(stderr, "cannot read %s\n", argv[1]);
        return 1;
    }
    LytkitArchive *archive = NULL;
    int failed = check(lytkit_archive_load(data, len, &archive), "load");
    free(data);
    if (failed) {
        return 1;
    }

    LytkitStage *stage = NULL;
    LytkitLayout layout = 0;
    failed = check(lytkit_stage_new(&stage), "stage") ||
             check(lytkit_layout_create(stage, archive, argv[2], &layout), "layout");
    /* The stage keeps the files it needs. */
    lytkit_archive_free(archive);
    failed = failed || draw(stage, layout, argv[3], strtoul(argv[4], NULL, 10));
    lytkit_stage_free(stage);
    if (failed) {
        return 1;
    }

    FILE *out = fopen(argv[5], "wb");
    if (!out) {
        fprintf(stderr, "cannot write %s\n", argv[5]);
        return 1;
    }
    failed = fwrite(pixels, 1, sizeof pixels, out) != sizeof pixels;
    failed = fclose(out) != 0 || failed;
    if (failed) {
        fprintf(stderr, "cannot write %s\n", argv[5]);
    }
    return failed;
}
