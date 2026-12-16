# Interface Repository example: robots and a central tool

Two robots each run their own Interface Repository (`rustorb-ifr`) with the
IDL they use. A central tool that has none of that IDL reads the robots'
port profiles, asks each robot's repository what the repository IDs of the
ports mean, calls a service port through the DII, and finally merges the
IDL of both robots with `rustorb-ifr2idl` to generate stubs from it.

The ports follow OpenRTM-aist: a data port names its data type by
repository ID (`dataport.data_type: IDL:RTC/TimedLong:1.0`), and a service
port carries the object reference of its interface, whose IOR holds the
repository ID of the interface. The tool goes through `lookup_id` only, so
the robots' ORBs do not need to know about the Interface Repository (any
ORB works, omniORB included).

| File | What it is |
| --- | --- |
| [idl/arm/](idl/arm) | The arm's IDL: `RTC::Time`, `RTC::TimedLong` and the service interface `SimpleService::MyService` |
| [idl/base/](idl/base) | The mobile base's IDL: the same `RTC` types and `RTC::TimedVelocity2D` |
| [arm.py](arm.py) | The arm: serves `MyService` and writes its port profile (`arm.json`) |
| [base.json](base.json) | The mobile base's port profile (data ports only) |
| [tool.py](tool.py) | The central tool: needs only the `rustorb` package |
| [run.sh](run.sh) | Runs it all on one host, the two IFRs on two ports, and checks the output against [expected.txt](expected.txt) |

```sh
pip install rustorb rustorb-idl
examples/ifr/run.sh
```

What `run.sh` does, step by step, as you would do it on real hosts:

```sh
# On each robot: the IDL it uses, as an IFR data file, served on port 12809.
rustorb-idl -bifr -C data -I idl/arm idl/arm/MyService.idl
rustorb-ifr -load-dir data

# On the central host: the port types through each robot's IFR...
python tool.py --robot arm corbaloc::arm-host:12809/InterfaceRepository arm.json \
               --robot base corbaloc::base-host:12809/InterfaceRepository base.json
# ...and the IDL of both, merged (it stops if the same repository ID is
# defined differently on the two robots), and stubs made from it.
rustorb-ifr2idl -o merged corbaloc::arm-host:12809/InterfaceRepository \
                          corbaloc::base-host:12809/InterfaceRepository
rustorb-idl -bpython -C gen -I merged merged/*.idl
```

The design is in [docs/interface-repository.md](../../docs/interface-repository.md).
