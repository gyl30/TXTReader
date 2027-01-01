find_package(Qt6 REQUIRED COMPONENTS Test)

function(add_qt_test name)
    add_executable(${name} ${name}.cpp)
    target_link_libraries(${name} PRIVATE txtreader_app Qt6::Test ${Boost_LIBRARIES})
    add_test(NAME ${name} COMMAND ${name})
    set_tests_properties(${name} PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen")
endfunction()

add_qt_test(test_text)
add_qt_test(test_reader)
add_qt_test(test_fuzz)

add_test(NAME test_fractional_scroll COMMAND test_reader
    scrolling_matches_a_full_repaint_in_both_directions
    search_highlights_follow_the_current_match_and_paper
    body_uses_background_text_color
    selected_text_stays_readable_over_search_matches
    changing_the_book_and_ink_repaints_the_same_lines)
set_tests_properties(test_fractional_scroll PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_SCALE_FACTOR=1.5")
