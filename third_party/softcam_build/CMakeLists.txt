# Builds memecam_cam.dll (softcam DirectShow filter + sender API) from a
# build-time patched copy of third_party/softcam/src (see build.rs).
cmake_minimum_required(VERSION 3.15)
cmake_policy(SET CMP0091 NEW)
project(memecam_cam CXX)

if(NOT SOFTCAM_SRC)
  message(FATAL_ERROR "SOFTCAM_SRC must point to the (patched) softcam src directory")
endif()

# Static CRT (/MT) so no VC++ redistributable is needed.
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded")
set(CMAKE_CXX_STANDARD 17)

file(GLOB BASECLASSES_SRC ${SOFTCAM_SRC}/baseclasses/*.cpp)
file(GLOB SOFTCAMCORE_SRC ${SOFTCAM_SRC}/softcamcore/*.cpp)

add_library(memecam_cam SHARED
  ${BASECLASSES_SRC}
  ${SOFTCAMCORE_SRC}
  ${SOFTCAM_SRC}/softcam/softcam.cpp
  ${SOFTCAM_SRC}/softcam/softcam.def
)
target_include_directories(memecam_cam PRIVATE
  ${SOFTCAM_SRC}
  ${SOFTCAM_SRC}/baseclasses
  ${SOFTCAM_SRC}/softcam
)
target_compile_definitions(memecam_cam PRIVATE WIN32 NDEBUG _CRT_SECURE_NO_WARNINGS UNICODE _UNICODE)
target_compile_options(memecam_cam PRIVATE /W1 /EHsc)
target_link_libraries(memecam_cam PRIVATE strmiids winmm ole32 oleaut32 uuid advapi32 user32 gdi32)
set_target_properties(memecam_cam PROPERTIES OUTPUT_NAME "memecam_cam")

install(TARGETS memecam_cam RUNTIME DESTINATION bin LIBRARY DESTINATION lib ARCHIVE DESTINATION lib)
