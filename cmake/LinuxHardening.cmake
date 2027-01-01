include(CheckCXXCompilerFlag)

add_library(txtreader_hardening INTERFACE)
target_compile_options(txtreader_hardening INTERFACE
    -Wall -Wextra -Wformat=2 -Werror=format-security -Wimplicit-fallthrough)
target_link_options(txtreader_hardening INTERFACE "LINKER:-z,noexecstack")

set(optimized "$<OR:$<CONFIG:Release>,$<CONFIG:RelWithDebInfo>,$<CONFIG:MinSizeRel>>")
check_cxx_compiler_flag(-fhardened TXTREADER_HAS_FHARDENED)
if(TXTREADER_HAS_FHARDENED)
    target_compile_options(txtreader_hardening INTERFACE "$<${optimized}:-fhardened>")
    target_link_options(txtreader_hardening INTERFACE "$<${optimized}:-fhardened>")
else()
    include(CheckPIESupported)
    check_pie_supported(LANGUAGES CXX)
    if(CMAKE_CXX_LINK_PIE_SUPPORTED)
        set_property(TARGET TXTReader PROPERTY POSITION_INDEPENDENT_CODE TRUE)
    endif()
    target_compile_options(txtreader_hardening INTERFACE
        "$<${optimized}:-fstack-protector-strong;-D_GLIBCXX_ASSERTIONS>")
    foreach(flag IN ITEMS -fstack-clash-protection -ftrivial-auto-var-init=zero)
        string(MAKE_C_IDENTIFIER "TXTREADER_HAS_${flag}" supported)
        check_cxx_compiler_flag("${flag}" ${supported})
        if(${supported})
            target_compile_options(txtreader_hardening INTERFACE "$<${optimized}:${flag}>")
        endif()
    endforeach()

    include(CheckCXXSourceCompiles)
    function(txtreader_check_fortify)
        set(CMAKE_TRY_COMPILE_CONFIGURATION Release)
        check_cxx_source_compiles([=[
            #ifdef _FORTIFY_SOURCE
            #error Toolchain already sets _FORTIFY_SOURCE
            #endif
            #define _FORTIFY_SOURCE 3
            #include <features.h>
            static_assert(__USE_FORTIFY_LEVEL == 3);
            int main() {}
        ]=] TXTREADER_CAN_ENABLE_FORTIFY_3)
    endfunction()
    txtreader_check_fortify()
    if(TXTREADER_CAN_ENABLE_FORTIFY_3)
        target_compile_definitions(txtreader_hardening INTERFACE "$<${optimized}:_FORTIFY_SOURCE=3>")
    endif()
    target_link_options(txtreader_hardening INTERFACE "$<${optimized}:LINKER:-z,relro,-z,now>")
endif()

foreach(target IN ITEMS encoding_detector chapter_parser)
    target_link_libraries(${target} PRIVATE txtreader_hardening)
endforeach()
target_link_libraries(txtreader_app PUBLIC txtreader_hardening)
