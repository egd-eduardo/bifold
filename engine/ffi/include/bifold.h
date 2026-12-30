/* C interface to the Bifold engine.
 *
 * Structured requests and replies are UTF-8 JSON. Directory listings, which can
 * hold millions of rows, use an opaque handle and plain structs instead.
 * Every `char *` returned must be released with bf_free. */
#ifndef BIFOLD_H
#define BIFOLD_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Call first in main: -1 if this is the app; anything else is the exit code of
 * its helper for administrator rights, which has done its work by then. */
int32_t bf_admin_serve(void);

typedef struct BfListing BfListing;

/* `name` is not NUL-terminated and is valid until the listing changes. */
typedef struct {
    const char *name;
    size_t name_len;
    uint64_t size;
    int64_t mtime;
    int64_t btime;
    uint32_t mode;
    uint32_t flags;
    bool selected;
} BfRow;

enum {
    BF_DIR = 1, BF_SYMLINK = 2, BF_HIDDEN = 4, BF_READ_ONLY = 8, BF_PARENT = 16,
    BF_BROKEN = 32, BF_ENCRYPTED = 64, BF_SIZE_KNOWN = 128, BF_EXECUTABLE = 256
};

/* {"op": name, ...} -> {"ok": value} or {"err": {kind, message, path}} */
char *bf_call(const char *request);
void bf_free(char *s);

/* Jobs run on their own thread. The callback arrives on that thread, with
 * {"event": "progress"|"ask"|"items"|"done"|"failed", "data": ...}; exactly one
 * "done" or "failed" ends the job. `json` is valid only during the call. */
typedef void (*BfEvent)(void *context, uint64_t job, const char *json);
uint64_t bf_job_start(const char *request, BfEvent callback, void *context);
void bf_job_pause(uint64_t job);
void bf_job_resume(uint64_t job);
void bf_job_cancel(uint64_t job);
void bf_job_answer(uint64_t job, const char *answer);

/* Moves one item to the Trash; returns NULL or a malloc'ed error message.
 * If known, *place becomes the malloc'ed path of the item in the Trash. */
typedef char *(*BfTrash)(const char *path, char **place);
void bf_set_trash(BfTrash trash);

/* Not thread-safe: use each handle from one thread at a time. */
BfListing *bf_listing_open(const char *location, const char *password, char **error);
void bf_listing_close(BfListing *l);
size_t bf_listing_count(const BfListing *l);
bool bf_listing_row(const BfListing *l, size_t row, BfRow *out);
void bf_listing_select(BfListing *l, size_t row, bool on);
/* {"op": "reload"|"sort"|"filter"|"select_all"|"invert"|"select"|"select_names"|"selected"|
 *        "find"|"find_prefix"|"set_size"|"stats", ...}, replies as bf_call. */
char *bf_listing_call(BfListing *l, const char *request);

#ifdef __cplusplus
}
#endif
#endif
