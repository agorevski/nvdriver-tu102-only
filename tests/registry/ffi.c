#define _POSIX_C_SOURCE 200809L
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <assert.h>
static unsigned allocations,attempts,fail_at;
static void *registry_alloc(size_t bytes);
static void registry_free(void *pointer);
static char *registry_strdup(const char *text);
#define calloc(count,bytes) registry_alloc((count)*(bytes))
#define free(pointer) registry_free(pointer)
#define strdup(text) registry_strdup(text)
#define NV_RS_REGISTRY_FIXTURE
#include "../../kernel-open/nvidia/registry_adapter.c"
#undef calloc
#undef free
#undef strdup
static void *registry_alloc(size_t bytes){attempts++;if(attempts==fail_at)return NULL;void *p=calloc(1,bytes);if(p)allocations++;return p;}
static void registry_free(void *p){if(p){assert(allocations);allocations--;free(p);}}
static char *registry_strdup(const char *s){size_t n=strlen(s)+1;char *p=registry_alloc(n);if(p)memcpy(p,s,n);return p;}
void fixture_registry_parameters(const char *text){registry_dwords=text;}
unsigned fixture_registry_allocations(void){return allocations;}
void fixture_registry_failure(unsigned at){attempts=0;fail_at=at;}
