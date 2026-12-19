cmake_minimum_required(VERSION 3.22.1)
project(llir_android_template C)

if(NOT DEFINED LLIR_GEN_DIR OR NOT EXISTS "${LLIR_GEN_DIR}/src/llir_module.c")
    message(FATAL_ERROR "LLIR_GEN_DIR must point to generated LLIR C/header output")
endif()

add_library(llir_module SHARED
    "${LLIR_GEN_DIR}/src/llir_module.c"
)

target_compile_options(llir_module PRIVATE
    -O2
    -std=c11
    -Wall
    -Wextra
    -Werror
    -Wno-unused-function
    -Wno-parentheses-equality
    -fvisibility=hidden
)

target_link_libraries(llir_module
    dl
    m
    log
)

add_library(llir_jni SHARED
    jni_bridge.c
    llir_android_host.c
    llir_android_net.c
    llir_android_audio.c
    llir_android_ui.c
    llir_android_services.c
)

target_include_directories(llir_jni PRIVATE
    "${LLIR_GEN_DIR}/include"
)

target_compile_options(llir_jni PRIVATE
    -O2
    -std=c11
    -Wall
    -Wextra
    -Werror
)

target_link_libraries(llir_jni
    llir_module
    log
)
