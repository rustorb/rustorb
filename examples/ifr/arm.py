"""The arm robot: serves the SimpleService::MyService of its service port
and writes its port profile, as an RTC would publish it, to a JSON file.

    rustorb-idl -bpython -C gen -I idl/arm idl/arm/BasicTypes.idl idl/arm/MyService.idl
    PYTHONPATH=gen python arm.py arm.json

The arm's ORB does not need to know about the Interface Repository: the
tool reads the repository IDs from the port profile and the IOR.
"""

import json
import sys

from rustorb import CORBA, PortableServer  # noqa: F401
import SimpleService__POA


class MyServiceImpl(SimpleService__POA.MyService):
    def __init__(self):
        self.history = []
        self.value = 0.0

    def echo(self, msg):
        self.history.append(msg)
        print("arm: echo", msg, flush=True)
        return msg

    def get_echo_history(self):
        return list(self.history)

    def set_value(self, value):
        self.value = value

    def get_value(self):
        return self.value


def main():
    orb = CORBA.ORB_init(sys.argv)
    poa = orb.resolve_initial_references("RootPOA")
    poa._get_the_POAManager().activate()
    service = MyServiceImpl()._this()

    # What an RTC's get_port_profiles() tells about its ports: a data port
    # names its data type by repository ID (dataport.data_type), a service
    # port carries the object references of its interfaces.
    profile = {
        "rtc": "Arm0",
        "ports": [
            {"name": "Arm0.position", "port_type": "DataOutPort",
             "dataport.data_type": "IDL:RTC/TimedLong:1.0"},
            {"name": "Arm0.myservice", "port_type": "CorbaPort",
             "interfaces": [{"instance_name": "myservice0", "type_name": "MyService",
                             "polarity": "PROVIDED", "ior": orb.object_to_string(service)}]},
        ],
    }
    with open(sys.argv[-1], "w") as f:
        json.dump(profile, f, indent=2)
    print("arm: ready", flush=True)
    orb.run()


if __name__ == "__main__":
    main()
