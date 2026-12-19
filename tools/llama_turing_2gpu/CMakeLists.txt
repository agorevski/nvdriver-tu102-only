cmake_minimum_required(VERSION 3.18)
project(llama_turing_2gpu LANGUAGES C CXX)

# Links llama_kv_harness against an installed llama.cpp tree (cmake --install
# <build> --prefix <dir>), found through CMAKE_PREFIX_PATH. The static CUDA
# backend needs the CUDA toolkit libraries, which ggml's package config pulls in.

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

set(LLAMA_CPP_COMMIT "unknown" CACHE STRING "llama.cpp commit the harness is built against")
set(LLAMA_CPP_BUILD "unknown" CACHE STRING "llama.cpp build tag (b<number>-<commit>)")
# ggml's installed package config does not carry ggml-cuda's private NCCL link
# for static builds; build.sh passes it here (empty when NCCL is off).
set(LLAMA_EXTRA_LINK_LIBS "" CACHE STRING "extra libraries for the static llama.cpp link")

find_package(llama REQUIRED)

add_executable(llama_kv_harness kv_harness.cpp)
# ggml's installed config omits ggml-cuda's private links for a static,
# non-GGML_STATIC build (cudart/cuBLAS, plus NCCL when enabled). Attach them to
# the imported ggml-cuda target so they land after libggml-cuda.a on the link line.
if(TARGET ggml::ggml-cuda AND NOT GGML_STATIC AND NOT GGML_SHARED_LIB)
    find_package(CUDAToolkit REQUIRED)
    set_property(TARGET ggml::ggml-cuda APPEND PROPERTY INTERFACE_LINK_LIBRARIES
        CUDA::cudart CUDA::cublas CUDA::cublasLt ${LLAMA_EXTRA_LINK_LIBS})
endif()
target_link_libraries(llama_kv_harness PRIVATE llama)
foreach(lib IN LISTS LLAMA_EXTRA_LINK_LIBS)
    if(IS_ABSOLUTE "${lib}")
        get_filename_component(lib_dir "${lib}" DIRECTORY)
        set_property(TARGET llama_kv_harness APPEND PROPERTY BUILD_RPATH "${lib_dir}")
        set_property(TARGET llama_kv_harness APPEND PROPERTY INSTALL_RPATH "${lib_dir}")
    endif()
endforeach()
target_compile_options(llama_kv_harness PRIVATE -O2 -Wall -Wextra)
target_compile_definitions(llama_kv_harness PRIVATE
    LLAMA_CPP_COMMIT="${LLAMA_CPP_COMMIT}"
    LLAMA_CPP_BUILD="${LLAMA_CPP_BUILD}")
install(TARGETS llama_kv_harness RUNTIME DESTINATION bin)
