cmake_minimum_required(VERSION 3.20)
project(pinball_gdext LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

# Usage:
#   1. Build the Rust FFI shared library from the repository root:
#        cargo build -p pinball-ffi --release
#   2. Build the GDExtension (supply GODOT_CPP_DIR or enable PINBALL_FETCH_GODOT_CPP):
#        cmake -B build -DGODOT_CPP_DIR=/path/to/godot-cpp -DCMAKE_BUILD_TYPE=Release
#        cmake --build build --parallel
#      Or fetch godot-cpp 4.2 automatically:
#        cmake -B build -DPINBALL_FETCH_GODOT_CPP=ON -DCMAKE_BUILD_TYPE=Release
#        cmake --build build --parallel

option(PINBALL_FETCH_GODOT_CPP "Fetch godot-cpp from GitHub if GODOT_CPP_DIR is not provided" OFF)
set(GODOT_CPP_DIR "" CACHE PATH "Path to godot-cpp checkout matching Godot 4.2+")
set(GODOT_CPP_TAG "godot-4.2.2-stable" CACHE STRING "godot-cpp git tag when fetching")
set(PINBALL_FFI_PROFILE "release" CACHE STRING "Cargo target profile directory (release or debug)")

get_filename_component(REPO_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/../../.." ABSOLUTE)
set(PINBALL_FFI_INCLUDE_DIR "${REPO_ROOT}/crates/pinball-ffi/include")
set(PINBALL_FFI_TARGET_DIR "${REPO_ROOT}/target/${PINBALL_FFI_PROFILE}")

if(WIN32)
    set(PINBALL_OS_DIR "windows")
    set(PINBALL_FFI_LIB_FILE "${PINBALL_FFI_TARGET_DIR}/pinball_ffi.dll.lib")
    set(PINBALL_FFI_RUNTIME_FILE "${PINBALL_FFI_TARGET_DIR}/pinball_ffi.dll")
    set(PINBALL_FFI_RUNTIME_DEST_NAME "pinball_ffi.dll")
    if(CMAKE_BUILD_TYPE STREQUAL "Debug")
        set(GDEXT_OUTPUT_NAME "pinball_gdext.windows.template_debug.x86_64")
    else()
        set(GDEXT_OUTPUT_NAME "pinball_gdext.windows.template_release.x86_64")
    endif()
else()
    set(PINBALL_OS_DIR "linux")
    set(PINBALL_FFI_LIB_FILE "${PINBALL_FFI_TARGET_DIR}/libpinball_ffi.so")
    set(PINBALL_FFI_RUNTIME_FILE "${PINBALL_FFI_TARGET_DIR}/libpinball_ffi.so")
    set(PINBALL_FFI_RUNTIME_DEST_NAME "libpinball_ffi.so")
    if(CMAKE_BUILD_TYPE STREQUAL "Debug")
        set(GDEXT_OUTPUT_NAME "pinball_gdext.linux.template_debug.x86_64")
    else()
        set(GDEXT_OUTPUT_NAME "pinball_gdext.linux.template_release.x86_64")
    endif()
endif()

if(NOT EXISTS "${PINBALL_FFI_INCLUDE_DIR}/pinball_ffi.h")
    message(FATAL_ERROR "pinball_ffi.h not found at ${PINBALL_FFI_INCLUDE_DIR}")
endif()

if(GODOT_CPP_DIR AND EXISTS "${GODOT_CPP_DIR}/CMakeLists.txt")
    add_subdirectory("${GODOT_CPP_DIR}" "${CMAKE_CURRENT_BINARY_DIR}/godot-cpp" EXCLUDE_FROM_ALL)
elseif(PINBALL_FETCH_GODOT_CPP)
    include(FetchContent)
    FetchContent_Declare(
        godot-cpp
        GIT_REPOSITORY https://github.com/godotengine/godot-cpp.git
        GIT_TAG ${GODOT_CPP_TAG}
        GIT_SHALLOW TRUE
    )
    FetchContent_MakeAvailable(godot-cpp)
else()
    message(FATAL_ERROR
        "Set -DGODOT_CPP_DIR=/path/to/godot-cpp or pass -DPINBALL_FETCH_GODOT_CPP=ON"
    )
endif()

add_library(pinball_gdext SHARED
    src/pinball_gdext.cpp
)

target_include_directories(pinball_gdext PRIVATE
    "${PINBALL_FFI_INCLUDE_DIR}"
    "${CMAKE_CURRENT_SOURCE_DIR}/src"
)

target_link_libraries(pinball_gdext PRIVATE
    godot::cpp
    "${PINBALL_FFI_LIB_FILE}"
)

if(UNIX AND NOT APPLE)
    set_target_properties(pinball_gdext PROPERTIES
        BUILD_WITH_INSTALL_RPATH TRUE
        INSTALL_RPATH "$ORIGIN"
    )
endif()

set(GDEXT_BIN_DIR "${CMAKE_CURRENT_SOURCE_DIR}/bin/${PINBALL_OS_DIR}")
set_target_properties(pinball_gdext PROPERTIES
    OUTPUT_NAME "${GDEXT_OUTPUT_NAME}"
    PREFIX "lib"
    RUNTIME_OUTPUT_DIRECTORY "${GDEXT_BIN_DIR}"
    RUNTIME_OUTPUT_DIRECTORY_DEBUG "${GDEXT_BIN_DIR}"
    RUNTIME_OUTPUT_DIRECTORY_RELEASE "${GDEXT_BIN_DIR}"
    LIBRARY_OUTPUT_DIRECTORY "${GDEXT_BIN_DIR}"
    LIBRARY_OUTPUT_DIRECTORY_DEBUG "${GDEXT_BIN_DIR}"
    LIBRARY_OUTPUT_DIRECTORY_RELEASE "${GDEXT_BIN_DIR}"
)
if(WIN32)
    set_target_properties(pinball_gdext PROPERTIES PREFIX "")
endif()

add_custom_command(TARGET pinball_gdext POST_BUILD
    COMMAND ${CMAKE_COMMAND} -E make_directory "${GDEXT_BIN_DIR}"
    COMMAND ${CMAKE_COMMAND} -E copy_if_different
        "${PINBALL_FFI_RUNTIME_FILE}"
        "${GDEXT_BIN_DIR}/${PINBALL_FFI_RUNTIME_DEST_NAME}"
    COMMENT "Copying ${PINBALL_FFI_RUNTIME_DEST_NAME} into ${GDEXT_BIN_DIR}"
)
