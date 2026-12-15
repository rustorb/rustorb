"""``omniORB.ir_idl``, where omniORBpy keeps its Interface Repository
stubs (``import omniORB.ir_idl``, then ``CORBA.Repository``,
``CORBA.InterfaceDef``...). With rustorb they are part of ``rustorb.CORBA``
(python/rustorb/ir_idl.py), which this module loads; they also load by
themselves the first time one of their names is used.
"""

from rustorb import CORBA as _CORBA
from rustorb import CORBA__POA as _CORBA__POA

_CORBA._NP_load_ir()

# The module names of the generated code, as in an omniidl *_idl.py file.
_0_CORBA = _CORBA
_0_CORBA__POA = _CORBA__POA
