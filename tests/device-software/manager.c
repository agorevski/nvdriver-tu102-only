#define NV_RS_SOFTWARE_MANAGER_FIXTURE
#include "../software-manager/fixture.h"
_Thread_local struct task_struct fixture_task;
_Thread_local bool fixture_process=true;
unsigned fixture_warnings;
#include "../../kernel-open/nvidia/software_manager_adapter.c"
