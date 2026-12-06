// Helpers shared by the rustorb classic C++ server and client: the same
// options and naming service handling as the other implementations, on the
// classic IDL to C++ mapping (rustorb-idl -bcxx, <rustorb/classic/CORBA.h>).
//
// Licensed under MIT OR Apache-2.0, like the rest of the rustorb core.

#ifndef RUSTORBCXX_COMMON_H
#define RUSTORBCXX_COMMON_H

#include <chrono>
#include <cstdlib>
#include <iostream>
#include <string>
#include <thread>
#include <vector>

#include "CosNamingRC.h"
#include "InteropTestRC.h"

struct Options {
  std::string naming;
  std::string name;
  std::string host;
  int port = 0;
  double timeout = 30.0;
  bool shutdown_server = false;
};

// Parses the options shared with the other implementations and builds the
// ORB_init argument vector. Unknown arguments are passed to ORB_init. Only
// the basic suite.
inline Options parse_args(int argc, char** argv, std::vector<std::string>& orb_args) {
  Options opt;
  orb_args.push_back(argv[0]);
  for (int i = 1; i < argc; ++i) {
    std::string a = argv[i];
    auto value = [&]() -> std::string {
      if (i + 1 >= argc) {
        std::cerr << "missing value for " << a << std::endl;
        std::exit(2);
      }
      return argv[++i];
    };
    if (a == "--naming") opt.naming = value();
    else if (a == "--name") opt.name = value();
    else if (a == "--host") opt.host = value();
    else if (a == "--port") opt.port = std::atoi(value().c_str());
    else if (a == "--timeout") opt.timeout = std::atof(value().c_str());
    else if (a == "--shutdown-server") opt.shutdown_server = true;
    else if (a == "--suite") {
      std::string suite = value();
      if (suite != "basic") {
        std::cerr << "the classic C++ implementation has the basic suite only" << std::endl;
        std::exit(2);
      }
    } else orb_args.push_back(a);
  }
  if (opt.naming.empty() || opt.name.empty()) {
    std::cerr << "usage: " << argv[0]
              << " --naming CORBALOC --name PATH [--host H] [--port N] [--timeout S]"
              << " [--shutdown-server] [--suite basic] [ORB options]" << std::endl;
    std::exit(2);
  }
  orb_args.push_back("-ORBInitRef");
  orb_args.push_back("NameService=" + opt.naming);
  const char* ssl = std::getenv("INTEROP_SSL");
  bool tls = ssl && *ssl;
  if (tls) {
    for (const char* a : {"-ORBsslCAFile", "/ca.pem", "-ORBsslKeyFile", "/server-bundle.pem"}) {
      orb_args.push_back(a[0] == '/' ? std::string(ssl) + a : std::string(a));
    }
    orb_args.push_back("-ORBsslVerifyClient");
    orb_args.push_back("required");
  }
  const char* unix_dir = std::getenv("INTEROP_UNIX");
  if (opt.port && unix_dir && *unix_dir) {
    orb_args.push_back("-ORBendPoint");
    orb_args.push_back(std::string("giop:unix:") + unix_dir + "/" + opt.host + "-" +
                       std::to_string(opt.port) + ".sock");
  } else if (opt.port) {
    orb_args.push_back("-ORBendPoint");
    orb_args.push_back((tls ? "giop:ssl:" : "giop:tcp:") + opt.host + ":" +
                       std::to_string(opt.port));
  }
  if (const char* giop = std::getenv("ORBmaxGIOPVersion")) {
    if (*giop) {
      orb_args.push_back("-ORBmaxGIOPVersion");
      orb_args.push_back(giop);
    }
  }
  if (const char* frag = std::getenv("INTEROP_FRAGMENT_SIZE")) {
    if (*frag) {
      orb_args.push_back("-ORBgiopFragmentSize");
      orb_args.push_back(frag);
    }
  }
  return opt;
}

inline CORBA::ORB_ptr orb_init(std::vector<std::string>& orb_args) {
  static std::vector<char*> argv;
  for (auto& a : orb_args) argv.push_back(const_cast<char*>(a.c_str()));
  argv.push_back(nullptr);
  int argc = static_cast<int>(orb_args.size());
  return CORBA::ORB_init(argc, argv.data());
}

inline CosNaming::Name to_name(const std::string& path) {
  CosNaming::Name name;
  size_t start = 0;
  while (start <= path.size()) {
    size_t end = path.find('/', start);
    if (end == std::string::npos) end = path.size();
    if (end > start) {
      CORBA::ULong n = name.length();
      name.length(n + 1);
      name[n].id = path.substr(start, end - start).c_str();
      name[n].kind = "";
    }
    start = end + 1;
  }
  return name;
}

// Calls fn until it stops throwing "not there yet" exceptions or the timeout
// passes, when the process exits with exit_code.
template <typename F>
auto retry(const char* what, F fn, double timeout, int exit_code = 1) -> decltype(fn()) {
  auto deadline = std::chrono::steady_clock::now() +
                  std::chrono::milliseconds(static_cast<long>(timeout * 1000));
  for (;;) {
    try {
      return fn();
    } catch (const CORBA::TRANSIENT&) {
    } catch (const CORBA::COMM_FAILURE&) {
    } catch (const CORBA::OBJECT_NOT_EXIST&) {
    } catch (const CosNaming::NamingContext::NotFound&) {
    }
    if (std::chrono::steady_clock::now() >= deadline) {
      std::cerr << "timed out waiting for " << what << std::endl;
      std::exit(exit_code);
    }
    std::this_thread::sleep_for(std::chrono::milliseconds(200));
  }
}

inline CosNaming::NamingContext_ptr root_context(CORBA::ORB_ptr orb, double timeout) {
  return retry("the naming service", [&]() -> CosNaming::NamingContext_ptr {
    CORBA::Object_var obj = orb->resolve_initial_references("NameService");
    CosNaming::NamingContext_ptr ctx = CosNaming::NamingContext::_narrow(obj);
    if (CORBA::is_nil(ctx)) throw CORBA::TRANSIENT();
    return ctx;
  }, timeout);
}

// A PERSISTENT / USER_ID child POA, so that object keys are fixed and GIOP
// captures are reproducible between runs; the manager is activated.
inline PortableServer::POA_ptr persistent_poa(CORBA::ORB_ptr orb, const char* name) {
  CORBA::Object_var obj = orb->resolve_initial_references("RootPOA");
  PortableServer::POA_var root = PortableServer::POA::_narrow(obj);
  PortableServer::POAManager_var mgr = root->the_POAManager();
  CORBA::PolicyList policies;
  policies.length(2);
  policies[0] = root->create_lifespan_policy(PortableServer::PERSISTENT);
  policies[1] = root->create_id_assignment_policy(PortableServer::USER_ID);
  PortableServer::POA_ptr poa = root->create_POA(name, mgr, policies);
  mgr->activate();
  return poa;
}

#endif
