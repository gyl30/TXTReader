cmake_minimum_required(VERSION 3.16)
project(TXTreader VERSION 0.0.1)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)
set(CMAKE_VERBOSE_MAKEFILE ON)

set(CMAKE_AUTOMOC ON)
set(CMAKE_AUTOUIC ON)
set(CMAKE_AUTORCC ON)
find_package(Qt6 REQUIRED COMPONENTS Widgets Core Svg)

set(Boost_USE_STATIC_LIBS ON)
set(Boost_USE_DEBUG_LIBS ON)
set(Boost_USE_RELEASE_LIBS ON)
set(Boost_USE_MULTITHREADED ON)
set(Boost_USE_STATIC_RUNTIME OFF)
find_package(Boost 1.83.0 REQUIRED COMPONENTS locale)
include_directories(${Boost_INCLUDE_DIRS})
message(STATUS "Found Boost:    V${Boost_VERSION} (in ${Boost_DIR})")

find_package(Iconv REQUIRED)
find_package(ICU QUIET COMPONENTS uc)
find_package(OpenSSL 1.1 QUIET COMPONENTS Crypto)

find_package(uchardet REQUIRED)
message(STATUS "Found uchardet: V${uchardet_VERSION} (in ${uchardet_DIR})")
get_filename_component(UCHARDET_CONFIG_PATH "${uchardet_DIR}" REALPATH)
get_filename_component(UCHARDET_INSTALL_PREFIX "${UCHARDET_CONFIG_PATH}" DIRECTORY)
get_filename_component(UCHARDET_INSTALL_PREFIX "${UCHARDET_INSTALL_PREFIX}" DIRECTORY)
get_filename_component(UCHARDET_INSTALL_PREFIX "${UCHARDET_INSTALL_PREFIX}" DIRECTORY)
set(UCHARDET_INCLUDE_DIR "${UCHARDET_INSTALL_PREFIX}/include")
message(STATUS "Uchardet include path: ${UCHARDET_INCLUDE_DIR}")

add_library(encoding_detector STATIC
    src/encoding/encoding_detector.cpp
    src/encoding/file_name_repair.cpp
    src/encoding/text_loader.cpp
)

target_include_directories(encoding_detector
    PRIVATE
    ${Boost_INCLUDE_DIRS}
    third/spdlog/include
    ${UCHARDET_INCLUDE_DIR}
)

target_link_libraries(encoding_detector
    PRIVATE
    Qt6::Core
    Iconv::Iconv
    uchardet::libuchardet
    ${Boost_LIBRARIES}
)

if(OpenSSL_FOUND)
    target_link_libraries(encoding_detector PRIVATE OpenSSL::Crypto)
    target_compile_definitions(encoding_detector PRIVATE TXTREADER_HAS_OPENSSL)
endif()

if(ICU_FOUND)
    target_link_libraries(encoding_detector PRIVATE ICU::uc)
    target_compile_definitions(encoding_detector PRIVATE TXTREADER_HAS_ICU)
endif()

add_library(chapter_parser STATIC
    src/parser/chapter_parser.cpp
    src/parser/excerpt.cpp
    src/parser/legacy_progress.cpp
)

target_include_directories(chapter_parser
    PRIVATE
    ${Boost_INCLUDE_DIRS}
    third/spdlog/include
    ${CMAKE_SOURCE_DIR}/src
)

target_link_libraries(chapter_parser
    PRIVATE
    Qt6::Core
)

add_library(txtreader_app STATIC
    log.cpp
    src/ui/app_theme.cpp
    src/ui/current_theme.cpp
    src/ui/dialogs.cpp
    src/ui/qt_text_translator.cpp
    src/ui/reader_appearance.cpp
    src/ui/reader_toolbar.cpp
    src/ui/reading_sidebar.cpp
    src/ui/theme_icons.cpp
    src/ui/themes/themes.qrc
    src/ui/reading_background.cpp
    src/ui/reading_status_bar.cpp
    src/ui/title_bar.cpp
    src/ui/window_chrome.cpp
    src/ui/reading_splitter.cpp
    tray_icon.cpp
    app_state.cpp
    main_window.cpp
    novel_view.cpp
    src/ui/reading_layout.cpp
    src/ui/reading_line_cache.cpp
    novel_manager.cpp
    app_controller.cpp
    settings_manager.cpp
)

target_include_directories(txtreader_app
    PUBLIC
    ${CMAKE_SOURCE_DIR}
    third/spdlog/include
)

target_link_libraries(txtreader_app
    PUBLIC
    Qt6::Widgets
    Qt6::Core
    Qt6::Svg
    encoding_detector
    chapter_parser
)

add_executable(TXTReader main.cpp)

target_link_libraries(TXTReader
    PRIVATE
    txtreader_app
    ${Boost_LIBRARIES}
)

if(CMAKE_SYSTEM_NAME STREQUAL "Linux" AND CMAKE_CXX_COMPILER_ID MATCHES "^(GNU|Clang)$" AND CMAKE_VERSION VERSION_GREATER_EQUAL 3.18)
    include(CheckLinkerFlag)
    check_linker_flag(CXX "LINKER:--gc-sections,--as-needed" TXTREADER_CAN_GC_SECTIONS)
    if(TXTREADER_CAN_GC_SECTIONS)
        foreach(target IN ITEMS encoding_detector chapter_parser txtreader_app TXTReader)
            target_compile_options(${target} PRIVATE
                "$<$<CONFIG:Release>:-ffunction-sections;-fdata-sections;-fvisibility=hidden;-fvisibility-inlines-hidden>")
        endforeach()
        target_link_options(TXTReader PRIVATE "$<$<CONFIG:Release>:LINKER:--gc-sections,--as-needed>")
    endif()
endif()

option(TXTREADER_HARDENING "Enable compiler and linker hardening on Linux" ON)
if(TXTREADER_HARDENING AND CMAKE_SYSTEM_NAME STREQUAL "Linux" AND CMAKE_CXX_COMPILER_ID MATCHES "^(GNU|Clang)$")
    include(cmake/LinuxHardening.cmake)
endif()

option(TXTREADER_BUILD_TESTS "Build unit tests" OFF)
if(TXTREADER_BUILD_TESTS)
    enable_testing()
    add_subdirectory(tests)
endif()

if(WIN32)
    set_target_properties(TXTReader PROPERTIES WIN32_EXECUTABLE ON)
endif()

include(GNUInstallDirs)

install(TARGETS TXTReader DESTINATION ${CMAKE_INSTALL_BINDIR})

set(CPACK_PACKAGE_NAME txtreader)
set(CPACK_PACKAGE_VERSION ${PROJECT_VERSION})
set(CPACK_PACKAGE_DESCRIPTION_SUMMARY "A simple TXT novel reader")
set(CPACK_PACKAGE_FILE_NAME "${CPACK_PACKAGE_NAME}-${CPACK_PACKAGE_VERSION}")
set(CPACK_PACKAGE_DESCRIPTION_FILE "${CMAKE_CURRENT_SOURCE_DIR}/description.txt")

set(CPACK_DEBIAN_PACKAGE_MAINTAINER "gyl30")
set(CPACK_DEBIAN_PACKAGE_DEPENDS "libqt6widgets6, libqt6gui6, libqt6core6, libqt6svg6")

set(CPACK_RPM_PACKAGE_GROUP "gyl30")
set(CPACK_RPM_PACKAGE_REQUIRES "qt6-qtbase, qt6-qtbase-gui, qt6-qtsvg")

include(CPack)
