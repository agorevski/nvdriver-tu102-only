#ifndef SOFTWARE_MANAGER_FIXTURE_H
#define SOFTWARE_MANAGER_FIXTURE_H
#include <assert.h>
#include <errno.h>
#include <pthread.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
struct task_struct { unsigned unused; };
extern _Thread_local struct task_struct fixture_task;
extern _Thread_local bool fixture_process;
extern unsigned fixture_warnings;
#define current (&fixture_task)
#define DEFINE_MUTEX(name) pthread_mutex_t name = PTHREAD_MUTEX_INITIALIZER
#define READ_ONCE(x) __atomic_load_n(&(x),__ATOMIC_ACQUIRE)
#define WRITE_ONCE(x,v) __atomic_store_n(&(x),(v),__ATOMIC_RELEASE)
#define in_interrupt() (!fixture_process)
#define irqs_disabled() false
#define in_atomic() false
#define WARN_ON(x) ((x) ? (++fixture_warnings, true) : false)
static inline void mutex_lock(pthread_mutex_t *m) { assert(!pthread_mutex_lock(m)); }
static inline void mutex_unlock(pthread_mutex_t *m) { assert(!pthread_mutex_unlock(m)); }
#endif
