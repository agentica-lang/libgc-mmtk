/* Limits as large as a size_t, before and after GC_init. Each case has a process of its own. */
#include "check.h"

#include <sys/wait.h>
#include <unistd.h>

static void run(size_t before, size_t after) {
  pid_t child = fork();
  CHECK(child >= 0);
  if (child == 0) {
    GC_set_max_heap_size(before);
    GC_init();
    GC_set_max_heap_size(after);
    CHECK(GC_malloc((size_t)1 << 47) == NULL);
    struct node *list = NULL;
    for (uint32_t i = 1; i <= 20000; i++) {
      list = push(list, 1000, i);
      CHECK(list != NULL);
    }
    CHECK(check_list(list) == 20000);
    exit(0);
  }
  int status;
  CHECK(waitpid(child, &status, 0) == child);
  CHECK(status == 0);
}

int main(void) {
  run(SIZE_MAX, SIZE_MAX);
  run((size_t)8 << 40, 0);
  run(0, SIZE_MAX);
  run(64 << 20, 0);
  return 0;
}
