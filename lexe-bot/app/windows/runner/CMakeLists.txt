cmake_minimum_required(VERSION 3.14)
project(runner LANGUAGES CXX)

# Define the application target. To change its name, change BINARY_NAME in the
# top-level CMakeLists.txt, not the value here, or `flutter run` will no longer
# work.
#
# Any new source files that you add to the application should be added here.
add_executable(${BINARY_NAME} WIN32
  "flutter_window.cpp"
  "main.cpp"
  "utils.cpp"
  "win32_window.cpp"
  "${FLUTTER_MANAGED_DIR}/generated_plugin_registrant.cc"
  "Runner.rc"
  "runner.exe.manifest"
)

# Apply the standard set of build settings. This can be removed for applications
# that need different build settings.
apply_standard_settings(${BINARY_NAME})

# Add preprocessor definitions for the build version.
target_compile_definitions(${BINARY_NAME} PRIVATE "FLUTTER_VERSION=\"${FLUTTER_VERSION}\"")
target_compile_definitions(${BINARY_NAME} PRIVATE "FLUTTER_VERSION_MAJOR=${FLUTTER_VERSION_MAJOR}")
target_compile_definitions(${BINARY_NAME} PRIVATE "FLUTTER_VERSION_MINOR=${FLUTTER_VERSION_MINOR}")
target_compile_definitions(${BINARY_NAME} PRIVATE "FLUTTER_VERSION_PATCH=${FLUTTER_VERSION_PATCH}")
target_compile_definitions(${BINARY_NAME} PRIVATE "FLUTTER_VERSION_BUILD=${FLUTTER_VERSION_BUILD}")

# The app's name, as Android names each flavor, in `app_name.h`, which
# `main.cpp` and `Runner.rc` include. Flutter has no flavors on Windows, so
# `LEXE_BOT_FLAVOR` in the environment names the flavor, as
# `just app build-windows` sets it beside the Dart define of that name. Each
# `flutter build` configures anew, so the name follows the environment of the
# latest build, and nothing caches it.
set(FLAVOR "$ENV{LEXE_BOT_FLAVOR}")
if(FLAVOR STREQUAL "" OR FLAVOR STREQUAL "design")
  set(APP_NAME "lexe.bot Design")
elseif(FLAVOR STREQUAL "dev")
  set(APP_NAME "lexe.bot Dev")
elseif(FLAVOR STREQUAL "staging")
  set(APP_NAME "lexe.bot Staging")
elseif(FLAVOR STREQUAL "prod")
  set(APP_NAME "lexe.bot")
else()
  message(FATAL_ERROR "Unknown LEXE_BOT_FLAVOR: \"${FLAVOR}\"")
endif()
file(CONFIGURE OUTPUT "${CMAKE_CURRENT_BINARY_DIR}/app_name.h"
  CONTENT "#define APP_NAME \"@APP_NAME@\"\n" @ONLY)
target_include_directories(${BINARY_NAME} PRIVATE "${CMAKE_CURRENT_BINARY_DIR}")

# Disable Windows macros that collide with C++ standard library functions.
target_compile_definitions(${BINARY_NAME} PRIVATE "NOMINMAX")

# Add dependency libraries and include directories. Add any application-specific
# dependencies here.
target_link_libraries(${BINARY_NAME} PRIVATE flutter flutter_wrapper_app)
target_link_libraries(${BINARY_NAME} PRIVATE "dwmapi.lib")
target_include_directories(${BINARY_NAME} PRIVATE "${CMAKE_SOURCE_DIR}")

# Run the Flutter tool portions of the build. This must not be removed.
add_dependencies(${BINARY_NAME} flutter_assemble)
