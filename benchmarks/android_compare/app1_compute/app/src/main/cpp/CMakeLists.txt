cmake_minimum_required(VERSION 3.22.1)
project(llir_bench1 C)

add_library(llir_module SHARED
    "${LLIR_GEN_DIR}/src/llir_module.c"
)
target_compile_options(llir_module PRIVATE -std=c11 -O2 -Wall -Wextra -Werror -Wno-unused-function -Wno-parentheses-equality -fvisibility=hidden)
target_link_libraries(llir_module dl m log)

add_library(llir_jni SHARED
    jni_bridge.c
    native_ref.c
)
target_include_directories(llir_jni PRIVATE "${LLIR_GEN_DIR}/include")
target_compile_options(llir_jni PRIVATE -std=c11 -O2 -Wall -Wextra -Werror)
target_link_libraries(llir_jni llir_module log)
