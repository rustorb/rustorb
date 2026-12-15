// The Interface Repository in the C++11 binding (#310): the stubs generated
// from InterfaceRepository.idl (CORBA::Repository, InterfaceDef, ...),
// Object::_get_interface and ORB::create_operation_list, against the
// rustorb-ifr daemon serving crates/rustorb-ifr/tests/data. tests/with_ifr.py
// starts the daemon and passes its corbaloc: URL in RUSTORB_TEST_IFR.

#include <cstdlib>
#include <iostream>
#include <string>
#include <thread>

#include "InterfaceRepository.hh"
#include "echo_impl.h"
#include "rustorb/dii.h"

static int failures = 0;

#define CHECK(cond)                                                              \
  do {                                                                           \
    if (!(cond)) {                                                               \
      std::cout << "FAIL line " << __LINE__ << ": " #cond << std::endl;          \
      ++failures;                                                                \
    }                                                                            \
  } while (0)

static const char* const ECHO_ID = "IDL:rustorb.org/InteropTest/Echo:1.0";

static CORBA::object_reference<CORBA::ORB> init(const std::string& id,
                                                std::vector<std::string> args) {
  args.insert(args.begin(), id);
  std::vector<char*> argv;
  for (auto& a : args) argv.push_back(&a[0]);
  argv.push_back(nullptr);
  int argc = static_cast<int>(args.size());
  return CORBA::ORB_init(argc, argv.data(), id);
}

static std::string serve(const CORBA::object_reference<CORBA::ORB>& orb) {
  auto root = IDL::traits<PortableServer::POA>::narrow(orb->resolve_initial_references("RootPOA"));
  root->the_POAManager()->activate();
  auto oid = root->activate_object(CORBA::make_reference<EchoImpl>(orb));
  return orb->object_to_string(root->id_to_reference(oid));
}

int main() {
  const char* url = std::getenv("RUSTORB_TEST_IFR");
  if (!url) {
    std::cout << "RUSTORB_TEST_IFR is not set (run through tests/with_ifr.py)" << std::endl;
    return 1;
  }
  std::string ifr = std::string("InterfaceRepository=") + url;
  try {
    auto client = init("ifr-client", {"-ORBInitRef", ifr});
    auto with_ifr =
        init("ifr-server", {"-ORBendPoint", "giop:tcp:127.0.0.1:", "-ORBInitRef", ifr});
    auto without = init("noifr-server", {"-ORBendPoint", "giop:tcp:127.0.0.1:"});
    auto echo_ifr = client->string_to_object(serve(with_ifr));
    auto echo_noifr = client->string_to_object(serve(without));

    // The repository through the stubs.
    auto repo = IDL::traits<CORBA::Repository>::narrow(
        client->resolve_initial_references("InterfaceRepository"));
    CHECK(repo != nullptr);
    CHECK(repo->def_kind() == CORBA::DefinitionKind::dk_Repository);
    auto echo_def = IDL::traits<CORBA::InterfaceDef>::narrow(repo->lookup_id(ECHO_ID));
    CHECK(echo_def != nullptr);
    CHECK(echo_def->name() == "Echo");
    CHECK(echo_def->absolute_name() == "::InteropTest::Echo");
    CHECK(echo_def->is_a(ECHO_ID));
    CHECK(echo_def->is_a("IDL:omg.org/CORBA/Object:1.0"));
    auto desc = echo_def->describe_interface();
    CHECK(desc.id() == ECHO_ID);
    bool found = false;
    for (const auto& op : desc.operations()) {
      if (op.name() != "divide") continue;
      found = true;
      CHECK(op.parameters().size() == 3);
      CHECK(op.parameters()[2].name() == "remainder");
      CHECK(op.parameters()[2].mode() == CORBA::ParameterMode::PARAM_OUT);
      CHECK(op.exceptions().size() == 1);
      CHECK(op.result()->kind() == CORBA::TCKind::tk_long);
    }
    CHECK(found);
    CHECK(repo->lookup_id("IDL:no/such:1.0") == nullptr);

    // StructMember, the runtime's class, through the generated codec.
    auto point = IDL::traits<CORBA::StructDef>::narrow(
        repo->lookup("InteropTest::Point"));
    CHECK(point != nullptr);
    auto members = point->members();
    CHECK(members.size() == 2);
    CHECK(members[0].name() == "x");
    CHECK(members[0].type()->kind() == CORBA::TCKind::tk_double);
    CHECK(members[0].type_def() != nullptr);
    CHECK(members[0].type_def()->def_kind() == CORBA::DefinitionKind::dk_Primitive);
    // The TypeCode of the struct goes into create_struct_tc unchanged.
    auto tc = client->create_struct_tc(point->id(), point->name(), members);
    CHECK(tc->equal(point->type()));

    // Writes are not implemented.
    try {
      echo_def->destroy();
      CHECK(false);
    } catch (const CORBA::NO_IMPLEMENT&) {
    }

    // _get_interface of a server with an IFR, and of one without.
    auto via = echo_ifr->_get_interface();
    CHECK(via != nullptr);
    CHECK(via->id() == ECHO_ID);
    CHECK(via->_is_equivalent(echo_def));
    CHECK(echo_ifr->_rorb_get_interface() != nullptr);
    try {
      echo_noifr->_get_interface();
      CHECK(false);
    } catch (const CORBA::INTF_REPOS& e) {
      CHECK(e.minor() == 0x4f4d0001u);
    }
    // A local object has no interface.
    try {
      client->resolve_initial_references("RootPOA")->_get_interface();
      CHECK(false);
    } catch (const CORBA::NO_IMPLEMENT&) {
    }

    // create_operation_list, then a DII call with it.
    auto divide = IDL::traits<CORBA::OperationDef>::narrow(via->lookup("divide"));
    CHECK(divide != nullptr);
    auto list = client->create_operation_list(divide);
    CHECK(list->count() == 3);
    CHECK(list->item(0)->name() == "a");
    CHECK(list->item(0)->flags() == CORBA::ARG_IN);
    CHECK(list->item(2)->name() == "remainder");
    CHECK(list->item(2)->flags() == CORBA::ARG_OUT);
    CHECK(list->item(2)->value().type()->kind() == CORBA::TCKind::tk_long);
    list->item(0)->value() <<= int32_t(17);
    list->item(1)->value() <<= int32_t(5);
    auto result = client->create_named_value();
    result->value() = rustorb::detail::typed_any(divide->result());
    CORBA::object_reference<CORBA::Request> req;
    echo_ifr->_create_request(nullptr, "divide", list, result, req, 0);
    req->invoke();
    int32_t quotient = 0, remainder = 0;
    CHECK(req->return_value() >>= quotient);
    CHECK(list->item(2)->value() >>= remainder);
    CHECK(quotient == 3);
    CHECK(remainder == 2);
    try {
      client->create_operation_list(CORBA::object_reference<CORBA::OperationDef>());
      CHECK(false);
    } catch (const CORBA::BAD_PARAM&) {
    }

    with_ifr->destroy();
    without->destroy();
    client->destroy();
  } catch (const CORBA::Exception& e) {
    std::cout << "CORBA exception: " << e << std::endl;
    return 1;
  }
  if (failures) {
    std::cout << failures << " failure(s)" << std::endl;
    return 1;
  }
  std::cout << "ifr: ok" << std::endl;
  return 0;
}
