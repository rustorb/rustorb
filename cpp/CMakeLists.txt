# The rustorb C++ binding: the headers in include/ (the IDL to C++11 mapping
# runtime, header only) on the C ABI of crates/rustorb-ffi, and its tests.
#
#   cmake -S cpp -B build/cpp -DIDL_PARSER_DIR=path/to/idl_parser
#   cmake --build build/cpp && ctest --test-dir build/cpp
#
# The build runs cargo for librustorb_ffi (static) and rustorb-idl -bc++11
# for the test IDLs; rustorb-idl needs idl_parser, importable or in
# IDL_PARSER_DIR. Set RUSTORB_FFI_LIBRARY to use a librustorb_ffi built
# elsewhere instead.
#
# Installing (docs/release.md): with -DRUSTORB_BUILD_TESTS=OFF only
# librustorb_ffi is built, and `cmake --install` puts the headers, the
# library and a CMake package (find_package(rustorb), the rustorb::rustorb
# target and rustorb_idl_generate()) under CMAKE_INSTALL_PREFIX.

cmake_minimum_required(VERSION 3.16)
project(rustorb_cpp VERSION 0.10.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

get_filename_component(RUSTORB_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/.." ABSOLUTE)
set(IDL_PARSER_DIR "" CACHE PATH "a checkout of idl_parser, if it is not importable")
set(RUSTORB_FFI_LIBRARY "" CACHE FILEPATH "librustorb_ffi to link (default: built with cargo)")
option(RUSTORB_BUILD_TESTS "build the tests (needs idl_parser)" ON)

find_package(Threads REQUIRED)
if(RUSTORB_BUILD_TESTS)
  find_package(Python3 3.9 REQUIRED COMPONENTS Interpreter)
endif()

if(RUSTORB_FFI_LIBRARY)
  add_custom_target(rustorb_ffi_build)
else()
  find_program(CARGO cargo REQUIRED)
  set(RUSTORB_FFI_LIBRARY
      "${RUSTORB_ROOT}/target/release/${CMAKE_STATIC_LIBRARY_PREFIX}rustorb_ffi${CMAKE_STATIC_LIBRARY_SUFFIX}")
  # Always run: cargo knows whether it is up to date.
  add_custom_target(rustorb_ffi_build ALL
    COMMAND "${CARGO}" build --release --locked -p rustorb-ffi
            --manifest-path "${RUSTORB_ROOT}/Cargo.toml"
    BYPRODUCTS "${RUSTORB_FFI_LIBRARY}"
    COMMENT "Building librustorb_ffi with cargo"
    VERBATIM)
endif()

add_library(rustorb INTERFACE)
add_dependencies(rustorb rustorb_ffi_build)
target_include_directories(rustorb INTERFACE
  "${CMAKE_CURRENT_SOURCE_DIR}/include"
  "${CMAKE_CURRENT_SOURCE_DIR}/classic/include"
  "${RUSTORB_ROOT}/crates/rustorb-ffi/include")
# What the static librustorb_ffi needs from the system (also written into
# the installed package).
set(RUSTORB_SYSTEM_LIBS ${CMAKE_DL_LIBS})
if(UNIX AND NOT APPLE)
  list(APPEND RUSTORB_SYSTEM_LIBS m)
elseif(APPLE)
  list(APPEND RUSTORB_SYSTEM_LIBS "-framework CoreFoundation" "-framework Security")
elseif(WIN32)
  list(APPEND RUSTORB_SYSTEM_LIBS ws2_32 userenv ntdll bcrypt)
endif()
target_link_libraries(rustorb INTERFACE "${RUSTORB_FFI_LIBRARY}" Threads::Threads ${RUSTORB_SYSTEM_LIBS})

include(GNUInstallDirs)
include(CMakePackageConfigHelpers)
get_filename_component(RUSTORB_FFI_LIBRARY_NAME "${RUSTORB_FFI_LIBRARY}" NAME)
install(DIRECTORY include/rustorb DESTINATION "${CMAKE_INSTALL_INCLUDEDIR}")
# The classic C++ mapping (<rustorb/classic/CORBA.h>, rustorb-idl -bcxx;
# docs/openrtm-cpp.md), next to it.
install(DIRECTORY classic/include/rustorb DESTINATION "${CMAKE_INSTALL_INCLUDEDIR}")
install(FILES "${RUSTORB_ROOT}/crates/rustorb-ffi/include/rustorb/rustorb.h"
        DESTINATION "${CMAKE_INSTALL_INCLUDEDIR}/rustorb")
install(FILES "${RUSTORB_FFI_LIBRARY}" DESTINATION "${CMAKE_INSTALL_LIBDIR}")
set(RUSTORB_CMAKE_DIR "${CMAKE_INSTALL_LIBDIR}/cmake/rustorb")
configure_package_config_file(cmake/rustorbConfig.cmake.in
  "${CMAKE_CURRENT_BINARY_DIR}/rustorbConfig.cmake"
  INSTALL_DESTINATION "${RUSTORB_CMAKE_DIR}"
  PATH_VARS CMAKE_INSTALL_INCLUDEDIR CMAKE_INSTALL_LIBDIR)
# 0.x: a minor version may break the API.
write_basic_package_version_file("${CMAKE_CURRENT_BINARY_DIR}/rustorbConfigVersion.cmake"
  COMPATIBILITY SameMinorVersion)
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/rustorbConfig.cmake"
              "${CMAKE_CURRENT_BINARY_DIR}/rustorbConfigVersion.cmake"
        DESTINATION "${RUSTORB_CMAKE_DIR}")

if(NOT RUSTORB_BUILD_TESTS)
  return()
endif()

# rustorb_idl_generate(<var> <idl>... [OPTIONS <option>...]): runs
# rustorb-idl -bc++11 on each IDL file (with the options, such as -Wbami)
# and appends the generated sources to <var>. rustorb-idl is the pinned
# one (pip install -r tools/rustorb-idl.txt), or the checkout in
# -DRUSTORB_IDL_DIR=...; -DIDL_PARSER_DIR=... puts an idl_parser checkout
# first.
set(RUSTORB_IDL_DIR "" CACHE PATH "a rustorb-idl checkout to use instead of the installed one")
set(RUSTORB_IDL_PYTHONPATH "")
set(RUSTORB_IDL_GENERATOR "")
if(RUSTORB_IDL_DIR)
  set(RUSTORB_IDL_PYTHONPATH "${RUSTORB_IDL_DIR}/python")
  file(GLOB RUSTORB_IDL_GENERATOR "${RUSTORB_IDL_DIR}/python/rustorb_idl/*.py")
endif()
if(IDL_PARSER_DIR)
  if(NOT RUSTORB_IDL_PYTHONPATH)
    set(RUSTORB_IDL_PYTHONPATH "${IDL_PARSER_DIR}")
  elseif(WIN32)
    set(RUSTORB_IDL_PYTHONPATH "${IDL_PARSER_DIR}\;${RUSTORB_IDL_PYTHONPATH}")
  else()
    set(RUSTORB_IDL_PYTHONPATH "${IDL_PARSER_DIR}:${RUSTORB_IDL_PYTHONPATH}")
  endif()
endif()
function(rustorb_idl_generate var)
  cmake_parse_arguments(PARSE_ARGV 1 RIG "" "" "OPTIONS")
  set(outdir "${CMAKE_CURRENT_BINARY_DIR}/idl")
  set(sources ${${var}})
  foreach(idl ${RIG_UNPARSED_ARGUMENTS})
    get_filename_component(base "${idl}" NAME_WE)
    add_custom_command(
      OUTPUT "${outdir}/${base}.hh" "${outdir}/${base}.cc"
      COMMAND "${CMAKE_COMMAND}" -E env "PYTHONPATH=${RUSTORB_IDL_PYTHONPATH}"
              "${Python3_EXECUTABLE}" -m rustorb_idl -bc++11 ${RIG_OPTIONS} -C "${outdir}" "${idl}"
      DEPENDS "${idl}" ${RUSTORB_IDL_GENERATOR}
      COMMENT "rustorb-idl -bc++11 ${base}.idl"
      VERBATIM)
    list(APPEND sources "${outdir}/${base}.cc")
  endforeach()
  set(${var} ${sources} PARENT_SCOPE)
endfunction()

# -DRUSTORB_SANITIZE=address builds the tests with AddressSanitizer, whose
# LeakSanitizer reports at exit what the C++ runtime and librustorb_ffi did
# not free (both allocate with the same malloc).
set(RUSTORB_SANITIZE "" CACHE STRING "sanitizers for the tests (-fsanitize=...)")
if(RUSTORB_SANITIZE)
  add_compile_options(-fsanitize=${RUSTORB_SANITIZE} -fno-omit-frame-pointer)
  add_link_options(-fsanitize=${RUSTORB_SANITIZE})
endif()

if(MSVC)
  set(RUSTORB_WARNINGS /W4)
else()
  set(RUSTORB_WARNINGS -Wall -Wextra -Werror)
endif()

enable_testing()

rustorb_idl_generate(MAPPING_SOURCES "${CMAKE_CURRENT_SOURCE_DIR}/tests/idl/CxxMapping.idl")
add_executable(test_mapping tests/test_mapping.cc ${MAPPING_SOURCES})
target_include_directories(test_mapping PRIVATE "${CMAKE_CURRENT_BINARY_DIR}/idl")
target_link_libraries(test_mapping PRIVATE rustorb)
target_compile_options(test_mapping PRIVATE ${RUSTORB_WARNINGS})
add_test(NAME mapping COMMAND test_mapping)

# The IDL 4 constructs of the C++ generator (int8, bitmask, bitset,
# annotations).
rustorb_idl_generate(IDL4_SOURCES "${CMAKE_CURRENT_SOURCE_DIR}/tests/idl/Idl4.idl")
add_executable(test_idl4 tests/test_idl4.cc ${IDL4_SOURCES})
target_include_directories(test_idl4 PRIVATE "${CMAKE_CURRENT_BINARY_DIR}/idl")
target_link_libraries(test_idl4 PRIVATE rustorb)
target_compile_options(test_idl4 PRIVATE ${RUSTORB_WARNINGS})
add_test(NAME idl4 COMMAND test_idl4)

# Callback AMI (docs/ami.md): sendc_, AMI_<I>Handler and
# Messaging::ExceptionHolder, generated with -Wbami.
rustorb_idl_generate(AMI_SOURCES "${CMAKE_CURRENT_SOURCE_DIR}/tests/idl/AmiTest.idl" OPTIONS -Wbami)
add_executable(test_ami tests/test_ami.cc ${AMI_SOURCES})
target_include_directories(test_ami PRIVATE "${CMAKE_CURRENT_BINARY_DIR}/idl")
target_link_libraries(test_ami PRIVATE rustorb)
target_compile_options(test_ami PRIVATE ${RUSTORB_WARNINGS})
add_test(NAME ami COMMAND test_ami)

# Servant managers, adapter activators and default servants.
add_executable(test_poa tests/test_poa.cc ${MAPPING_SOURCES})
target_include_directories(test_poa PRIVATE "${CMAKE_CURRENT_BINARY_DIR}/idl")
target_link_libraries(test_poa PRIVATE rustorb)
target_compile_options(test_poa PRIVATE ${RUSTORB_WARNINGS})
add_test(NAME poa COMMAND test_poa)

# The interop test cases of interop/impls/rustorbcpp, in one process.
rustorb_idl_generate(INTEROP_SOURCES "${RUSTORB_ROOT}/interop/idl/InteropTest.idl")
add_executable(test_interop tests/test_interop.cc ${INTEROP_SOURCES})
target_include_directories(test_interop PRIVATE
  "${CMAKE_CURRENT_BINARY_DIR}/idl" "${RUSTORB_ROOT}/interop/impls/rustorbcpp")
target_link_libraries(test_interop PRIVATE rustorb)
target_compile_options(test_interop PRIVATE ${RUSTORB_WARNINGS})
add_test(NAME interop COMMAND test_interop)
# Bidirectional GIOP: a callback over the client's connection, in one process.
add_executable(test_bidir tests/test_bidir.cc ${INTEROP_SOURCES})
target_include_directories(test_bidir PRIVATE
  "${CMAKE_CURRENT_BINARY_DIR}/idl" "${RUSTORB_ROOT}/interop/impls/rustorbcpp")
target_link_libraries(test_bidir PRIVATE rustorb)
target_compile_options(test_bidir PRIVATE ${RUSTORB_WARNINGS})
add_test(NAME bidir COMMAND test_bidir)
# any and TypeCode: the stage 2 interop cases, in one process.
rustorb_idl_generate(ANY_SOURCES "${RUSTORB_ROOT}/interop/idl/AnyTest.idl"
                     "${RUSTORB_ROOT}/interop/idl/AnyTestHidden.idl")
add_executable(test_any tests/test_any.cc ${ANY_SOURCES})
target_include_directories(test_any PRIVATE
  "${CMAKE_CURRENT_BINARY_DIR}/idl" "${RUSTORB_ROOT}/interop/impls/rustorbcpp")
target_link_libraries(test_any PRIVATE rustorb)
target_compile_options(test_any PRIVATE ${RUSTORB_WARNINGS})
add_test(NAME any COMMAND test_any)
# Valuetypes and abstract interfaces: their interop cases, in one process.
rustorb_idl_generate(VALUE_SOURCES "${RUSTORB_ROOT}/interop/idl/ValueTest.idl")
rustorb_idl_generate(ABSTRACT_SOURCES "${RUSTORB_ROOT}/interop/idl/AbstractTest.idl")
add_executable(test_value tests/test_value.cc ${VALUE_SOURCES} ${ABSTRACT_SOURCES})
target_include_directories(test_value PRIVATE
  "${CMAKE_CURRENT_BINARY_DIR}/idl" "${RUSTORB_ROOT}/interop/impls/rustorbcpp")
target_link_libraries(test_value PRIVATE rustorb)
target_compile_options(test_value PRIVATE ${RUSTORB_WARNINGS})
add_test(NAME value COMMAND test_value)
# DynamicAny, on the types of AnyTest.idl and ValueTest.idl.
add_executable(test_dynany tests/test_dynany.cc ${ANY_SOURCES} ${VALUE_SOURCES})
target_include_directories(test_dynany PRIVATE
  "${CMAKE_CURRENT_BINARY_DIR}/idl" "${RUSTORB_ROOT}/interop/impls/rustorbcpp")
target_link_libraries(test_dynany PRIVATE rustorb)
target_compile_options(test_dynany PRIVATE ${RUSTORB_WARNINGS})
add_test(NAME dynany COMMAND test_dynany)
# The classic C++ mapping runtime on its own (classic/, docs/openrtm-cpp.md).
add_executable(test_classic_runtime classic/tests/test_runtime.cc)
target_link_libraries(test_classic_runtime PRIVATE rustorb)
target_compile_options(test_classic_runtime PRIVATE ${RUSTORB_WARNINGS})
add_test(NAME classic_runtime COMMAND test_classic_runtime)
# ...and through code from rustorb-idl -bcxx (<name>RC.h / <name>RC.cc).
set(classic_idl "${CMAKE_CURRENT_SOURCE_DIR}/classic/tests/idl/ClassicEcho.idl")
add_custom_command(
  OUTPUT "${CMAKE_CURRENT_BINARY_DIR}/idl/ClassicEchoRC.h" "${CMAKE_CURRENT_BINARY_DIR}/idl/ClassicEchoRC.cc"
  COMMAND "${CMAKE_COMMAND}" -E env "PYTHONPATH=${RUSTORB_IDL_PYTHONPATH}"
          "${Python3_EXECUTABLE}" -m rustorb_idl -bcxx -C "${CMAKE_CURRENT_BINARY_DIR}/idl" "${classic_idl}"
  DEPENDS "${classic_idl}" ${RUSTORB_IDL_GENERATOR}
  COMMENT "rustorb-idl -bcxx ClassicEcho.idl"
  VERBATIM)
add_executable(test_classic_generated classic/tests/test_generated.cc
  "${CMAKE_CURRENT_BINARY_DIR}/idl/ClassicEchoRC.cc")
target_include_directories(test_classic_generated PRIVATE "${CMAKE_CURRENT_BINARY_DIR}/idl")
target_link_libraries(test_classic_generated PRIVATE rustorb)
target_compile_options(test_classic_generated PRIVATE ${RUSTORB_WARNINGS})
add_test(NAME classic_generated COMMAND test_classic_generated)
# The DII and the DSI of the classic mapping (classic/include/rustorb/classic/detail/dii.h).
add_executable(test_classic_dii classic/tests/test_dii.cc
  "${CMAKE_CURRENT_BINARY_DIR}/idl/ClassicEchoRC.cc")
target_include_directories(test_classic_dii PRIVATE "${CMAKE_CURRENT_BINARY_DIR}/idl")
target_link_libraries(test_classic_dii PRIVATE rustorb)
target_compile_options(test_classic_dii PRIVATE ${RUSTORB_WARNINGS})
add_test(NAME classic_dii COMMAND test_classic_dii)
# Client call timeouts, against a server that never answers (POSIX sockets).
if(UNIX)
  add_executable(test_timeout tests/test_timeout.cc)
  target_link_libraries(test_timeout PRIVATE rustorb)
  target_compile_options(test_timeout PRIVATE ${RUSTORB_WARNINGS})
  add_test(NAME timeout COMMAND test_timeout)
  set_tests_properties(timeout PROPERTIES TIMEOUT 120)
endif()
# ORB operations: create_policy, initial references, policy overrides.
add_executable(test_orb_ops tests/test_orb_ops.cc)
target_link_libraries(test_orb_ops PRIVATE rustorb)
target_compile_options(test_orb_ops PRIVATE ${RUSTORB_WARNINGS})
add_test(NAME orb_ops COMMAND test_orb_ops)
# Portable Interceptors and IOP::Codec.
add_executable(test_pi tests/test_pi.cc ${INTEROP_SOURCES})
target_include_directories(test_pi PRIVATE
  "${CMAKE_CURRENT_BINARY_DIR}/idl" "${RUSTORB_ROOT}/interop/impls/rustorbcpp")
target_link_libraries(test_pi PRIVATE rustorb)
target_compile_options(test_pi PRIVATE ${RUSTORB_WARNINGS})
add_test(NAME pi COMMAND test_pi)
# The DII and the DSI: requests and dynamic servants, with the interop
# suites driven through them and the interceptors that see them.
add_executable(test_dii tests/test_dii.cc ${INTEROP_SOURCES} ${ANY_SOURCES} ${VALUE_SOURCES})
target_include_directories(test_dii PRIVATE
  "${CMAKE_CURRENT_BINARY_DIR}/idl" "${RUSTORB_ROOT}/interop/impls/rustorbcpp")
target_link_libraries(test_dii PRIVATE rustorb)
target_compile_options(test_dii PRIVATE ${RUSTORB_WARNINGS})
add_test(NAME dii COMMAND test_dii)
# Servants, references, exceptions, TypeCodes and anys made and dropped
# many times; with RUSTORB_SANITIZE=address, LeakSanitizer checks the rest.
add_executable(test_leak tests/test_leak.cc ${INTEROP_SOURCES} ${ANY_SOURCES})
target_include_directories(test_leak PRIVATE
  "${CMAKE_CURRENT_BINARY_DIR}/idl" "${RUSTORB_ROOT}/interop/impls/rustorbcpp")
target_link_libraries(test_leak PRIVATE rustorb)
target_compile_options(test_leak PRIVATE ${RUSTORB_WARNINGS})
add_test(NAME leak COMMAND test_leak)
# The Interface Repository (docs/interface-repository.md): the stubs of
# InterfaceRepository.idl, Object::_get_interface and
# ORB::create_operation_list against the rustorb-ifr daemon, which
# tests/with_ifr.py starts (RUSTORB_IFR names a built one; the default is
# built with cargo).
set(RUSTORB_IFR "" CACHE FILEPATH "the rustorb-ifr daemon for the IFR tests (default: built with cargo)")
if(RUSTORB_IFR)
  add_custom_target(rustorb_ifr_build)
else()
  find_program(CARGO cargo REQUIRED)
  set(RUSTORB_IFR "${RUSTORB_ROOT}/target/release/rustorb-ifr${CMAKE_EXECUTABLE_SUFFIX}")
  add_custom_target(rustorb_ifr_build ALL
    COMMAND "${CARGO}" build --release --locked -p rustorb-ifr --bin rustorb-ifr
            --manifest-path "${RUSTORB_ROOT}/Cargo.toml"
    BYPRODUCTS "${RUSTORB_IFR}"
    COMMENT "Building rustorb-ifr with cargo"
    VERBATIM)
  add_dependencies(rustorb_ifr_build rustorb_ffi_build)
endif()
set(IFR_IDL "${RUSTORB_ROOT}/crates/rustorb-ifr/idl/InterfaceRepository.idl")
set(IFR_DATA "${RUSTORB_ROOT}/crates/rustorb-ifr/tests/data")
set(WITH_IFR "${Python3_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/tests/with_ifr.py"
    "${RUSTORB_IFR}" "${IFR_DATA}")
rustorb_idl_generate(IFR_SOURCES "${IFR_IDL}")
add_executable(test_ifr tests/test_ifr.cc ${IFR_SOURCES} ${INTEROP_SOURCES})
target_include_directories(test_ifr PRIVATE
  "${CMAKE_CURRENT_BINARY_DIR}/idl" "${RUSTORB_ROOT}/interop/impls/rustorbcpp")
target_link_libraries(test_ifr PRIVATE rustorb)
target_compile_options(test_ifr PRIVATE ${RUSTORB_WARNINGS})
add_dependencies(test_ifr rustorb_ifr_build)
add_test(NAME ifr COMMAND ${WITH_IFR} $<TARGET_FILE:test_ifr>)
# ...and the same in the classic mapping (-bcxx).
add_custom_command(
  OUTPUT "${CMAKE_CURRENT_BINARY_DIR}/idl/InterfaceRepositoryRC.h"
         "${CMAKE_CURRENT_BINARY_DIR}/idl/InterfaceRepositoryRC.cc"
  COMMAND "${CMAKE_COMMAND}" -E env "PYTHONPATH=${RUSTORB_IDL_PYTHONPATH}"
          "${Python3_EXECUTABLE}" -m rustorb_idl -bcxx -C "${CMAKE_CURRENT_BINARY_DIR}/idl" "${IFR_IDL}"
  DEPENDS "${IFR_IDL}" ${RUSTORB_IDL_GENERATOR}
  COMMENT "rustorb-idl -bcxx InterfaceRepository.idl"
  VERBATIM)
add_executable(test_classic_ifr classic/tests/test_ifr.cc
  "${CMAKE_CURRENT_BINARY_DIR}/idl/InterfaceRepositoryRC.cc")
target_include_directories(test_classic_ifr PRIVATE "${CMAKE_CURRENT_BINARY_DIR}/idl")
target_link_libraries(test_classic_ifr PRIVATE rustorb)
target_compile_options(test_classic_ifr PRIVATE ${RUSTORB_WARNINGS})
add_dependencies(test_classic_ifr rustorb_ifr_build)
add_test(NAME classic_ifr COMMAND ${WITH_IFR} $<TARGET_FILE:test_classic_ifr>)
set_tests_properties(mapping ami poa interop any value dynany orb_ops pi dii leak classic_runtime
                     classic_generated classic_dii ifr classic_ifr
                     PROPERTIES TIMEOUT 120)
if(RUSTORB_SANITIZE MATCHES "address")
  # The servant of this one receives and returns valuetype graphs with
  # cycles, which the shared_ptr based mapping does not free (the
  # application breaks them, but cannot for a result; docs/valuetype.md).
  # It still runs with AddressSanitizer.
  set_tests_properties(value dii PROPERTIES ENVIRONMENT "ASAN_OPTIONS=detect_leaks=0")
endif()
