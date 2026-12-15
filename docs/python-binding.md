# Python バインディング（PyO3）

Oct 28, 2026 · @ysuga · M3

rustorb の Python パッケージ `rustorb` のうち、ORB 本体をつなぐネイティブモジュール `rustorb._native`（`crates/rustorb-python`、PyO3）と、その上に載る標準マッピング（`CORBA.ORB_init`、`PortableServer`）の構成をまとめる。M3 の完了条件は「omniORBpy 向けに書いたクライアント・サーバーが import の書き換えだけで rustorb 上で動き、omniORBpy・omniORB C++ と相互接続できること」で、`interop/run-matrix.sh` の `rustorbpy` で判定する。

## 構成

| 場所 | 内容 |
| --- | --- |
| `crates/rustorb-python` | ネイティブモジュール `rustorb._native`（PyO3、abi3-py39）。`Orb`、`ObjRef`、`Poa`、`PoaManager` と、TypeCode に従うマーシャリング |
| `python/rustorb/CORBA.py` | `ORB_init`、`ORB`（`create_policy`、`register_initial_reference` など、[orb-operations.md](orb-operations.md)）、`Object`（`_narrow`、`_is_a`、`_is_equivalent`、`_hash`、`_non_existent`、ポリシーの操作）、`Policy`、`PolicyManager`、`PolicyCurrent`、例外、TypeCode |
| `python/rustorb/Messaging.py`、`TimeBase.py` | `RelativeRoundtripTimeoutPolicy` と `TimeT` の TypeCode |
| `python/rustorb/BiDirPolicy.py` | 双方向 GIOP の `BidirectionalPolicy`（[bidir-giop.md](bidir-giop.md)） |
| `python/rustorb/PortableServer.py` | `Servant`（`_this`、`_default_POA`）、`POA`、`POAManager`、`Current`、ポリシーの値と `create_*_policy`、`ForwardRequest` と POA の例外 |
| `python/rustorb/PortableServer__POA.py` | `ServantActivator`、`ServantLocator`、`AdapterActivator` のスケルトン |
| `python/rustorb/ir_idl.py`、`CORBA__POA.py` | Interface Repository のスタブとスケルトン（`CORBA.Repository`、`CORBA.InterfaceDef` など）。`crates/rustorb-ifr/idl/InterfaceRepository.idl` から `python/generate-ir.sh` で生成し、最初に使ったときに `CORBA`・`CORBA__POA` に読み込む（下の「Interface Repository」） |
| `python/rustorb/_native.pyi` | ネイティブモジュールの型スタブ |
| `python/pyproject.toml` | maturin でホイールを作る設定（`pip install ./python`） |
| `python/build-native.sh` | ネイティブモジュールをビルドしてソースツリーの `python/rustorb/` に置く（テスト用） |

ライセンスはコアと同じ MIT OR Apache-2.0。

## 使い方

```sh
pip install ./python                 # maturin でビルドしてインストール
python/build-native.sh               # またはソースツリーで使う
```

```python
import sys
from rustorb import CORBA, PortableServer
import Example, Example__POA          # rustorb-idl -bpython の生成物

orb = CORBA.ORB_init(sys.argv)       # -ORBInitRef などは取り除かれる
poa = orb.resolve_initial_references("RootPOA")
poa._get_the_POAManager().activate()
ref = Servant()._this()              # RootPOA で暗黙に活性化
orb.run()                            # Ctrl-C で KeyboardInterrupt
```

omniORBpy のコードは `from omniORB import CORBA, PortableServer` を `from rustorb import CORBA, PortableServer` に替え、スタブを `rustorb-idl -bpython` で作り直せば動く（`interop/impls/rustorbpy` は omniORBpy の相互接続用クライアント・サーバーを、この書き換えだけで動かしている）。`from omniORB import ...` のまま動かす互換シムは、計画どおり別パッケージで後から用意する。

## 設計

### マーシャリングは2段階

Python の値は、まず GIL を持ったまま型を確かめて Rust の中間値（`value::Value`）にし、CDR への書き込みは GIL を手放してから行う。返事も同様に、CDR の読み取りは GIL なし、Python の値にするところだけ GIL を取る。

- 要求の送信、転送（`LOCATION_FORWARD`）による再送、返事の待ち合わせの間、ほかの Python スレッドが動ける
- サーバント側は、引数の読み取りと結果の書き込みを GIL なしで行い、Python のメソッドを呼ぶ間だけ GIL を取る
- 型の誤りは送信前に `BAD_PARAM`（completed NO）になる

型の情報は生成コードの `CORBA.TypeCode` そのもの。操作ごとに最初の呼び出しで Rust の木（`tc::Tc`）に変換し、`_rt.Operation` の `_native` スロットに置く。再帰型は同じセルを指す循環になる（TypeCode はモジュールと同じだけ生きるので解放しない）。

### スレッドと GIL

決定済みのスレッドモデル（I/O は ORB 内部の tokio、サーバントは長寿命のアップコール用スレッドプール）のまま、Python 側は次のようにする。

- ORB・オブジェクト参照・POA の呼び出しは、待つ可能性があるものはすべて GIL を手放して実行する。サーバント内からの入れ子呼び出しや、同一 ORB 内の呼び出し（呼び出し元のスレッドでサーバントを実行する）でもデッドロックしない
- アップコールのスレッドは長寿命なので、GIL の取得はアップコールごとに1回で済む
- `orb.run()` は 100 ms ごとに Python のシグナルを確認する（コアに `Orb::run_timeout` を追加）。Ctrl-C で `KeyboardInterrupt` になる
- 終了時は `atexit` で ORB を `destroy` し、実行中の要求を Python が動けるうちに終わらせる

### サーバントの同一性

POA はサーバントを `Arc` のアドレスで見分ける（`servant_to_id`、UNIQUE_ID）。Python のサーバントオブジェクトごとに `PyServant` を1つだけ作り、オブジェクトのアドレスから弱参照で引く。POA が手放せば `PyServant` も消え、Python のオブジェクトへの参照も外れる（循環参照を作らない）。`id_to_servant` などで POA から返るサーバントは、同じ Python オブジェクトに戻す。

## 値の表現

IDL to Python マッピングと omniORBpy の Python 3 版に合わせる。

| IDL | Python |
| --- | --- |
| 整数型、`octet` | `int`（範囲外は `BAD_PARAM`） |
| `float`、`double` | `float` |
| `boolean` | `bool`（送信時は真偽値として評価） |
| `char`、`wchar` | 長さ1の `str`（`wchar` は UTF-16 の1単位に収まるもの） |
| `string`、`wstring` | `str`（上限付きは文字数で確認） |
| `sequence<octet>`、`octet` の配列 | `bytes`（送信時は整数のリストも可） |
| `sequence<char>`、`char` の配列 | `str`（送信時は `bytes` も可） |
| その他の sequence・配列 | `list`（送信時はタプルも可。配列は長さを確認） |
| struct・例外 | 生成クラスのインスタンス（メンバー名が Python の予約語なら `_` 付きの属性） |
| union | 生成クラス（`_d`、`_v`）。判別子に合うラベルがなく default もなければ値なし |
| enum | 列挙子（`EnumItem`）。別の enum の列挙子は `BAD_PARAM` |
| `fixed` | `CORBA.fixed`（桁数・小数桁を超えると `BAD_PARAM`） |
| オブジェクト参照 | スタブ（IOR の型 ID が既知でその派生なら最派生のスタブ）、nil は `None` |
| `any` | `CORBA.Any`（受け取った型が生成コードになければ TypeCode とクラスをその場で作る。[any-typecode.md](any-typecode.md)） |
| `TypeCode` | `CORBA.TypeCode` |

valuetype（custom・`supports`・操作を含む）は [valuetype.md](valuetype.md) のとおり。`long double` は `float`（[long-double.md](long-double.md)）。

## 例外

| 場面 | 結果 |
| --- | --- |
| サーバントが宣言されたユーザー例外を送出 | そのユーザー例外を返す |
| サーバントが `CORBA.SystemException` を送出 | そのまま返す |
| サーバントが宣言されていないユーザー例外を送出 | `UNKNOWN`（minor `0x4f4d0001`、COMPLETED_MAYBE） |
| サーバントがその他の Python 例外を送出 | `UNKNOWN`（minor 0、COMPLETED_MAYBE）。トレースバックを標準エラーに出す |
| サーバントに操作のメソッドがない | `NO_IMPLEMENT`（COMPLETED_NO） |
| サーバントの戻り値が型に合わない | `BAD_PARAM`（COMPLETED_MAYBE） |
| クライアントの引数が型に合わない | 送信前に `BAD_PARAM`（COMPLETED_NO） |
| 返ってきたユーザー例外が操作で宣言されていない | `UNKNOWN`（minor `0x4f4d0001`、COMPLETED_YES） |

POA の操作の例外は `PortableServer.POA.ObjectNotActive` など標準の例外クラス（リポジトリIDは `IDL:omg.org/PortableServer/...:2.3`）。servant manager の `incarnate`・`preinvoke` は `PortableServer.ForwardRequest(ref)` で転送できる。

サーバント側の minor コードのうち、メソッドがない場合と Python 例外の場合は omniORBpy と突き合わせていない（omniORBpy のソースは読まない方針のため、必要になったら相互接続で実測して合わせる）。

## Portable Interceptors

`rustorb.PortableInterceptor` と `rustorb.IOP`（[portable-interceptors.md](portable-interceptors.md)）。標準の Python マッピングどおり、`ORBInitializer`・`ClientRequestInterceptor`・`ServerRequestInterceptor`・`IORInterceptor` を継承して書き、`PortableInterceptor.register_orb_initializer(init)` を `CORBA.ORB_init` の前に呼ぶ（登録はプロセス全体で、その後に作る ORB すべてに効く）。

- 属性は `_get_name()`、`ri._get_operation()` のようなメソッド。インターセプターの名前は `_get_name()` の値で、既定の `_get_name` は `name` 属性（なければ `""`）を返す
- 点はコアから GIL を取って呼ぶ。クライアントの点は呼び出したスレッド、サーバーの点はサーバントのスレッド。情報のオブジェクトはその点の間だけ有効で、取っておいて後で使うと `BAD_INV_ORDER`（minor 14）
- 例外：`PortableInterceptor.ForwardRequest(obj)` は転送（`LOCATION_FORWARD` と同じく、その参照の以後の呼び出しも転送先へ行く）、CORBA のシステム例外はそのまま、それ以外の Python 例外は `UNKNOWN`。`ORBInitInfo.DuplicateName`、`InvalidName`、`InvalidSlot`、`IOP.Codec.FormatMismatch` などは IDL どおりのユーザー例外
- `orb.resolve_initial_references("PICurrent")`・`("CodecFactory")`。`ORBInitInfo.resolve_initial_references` は `post_init` だけ（`pre_init` では `BAD_INV_ORDER`）
- `arguments`・`result` は DII / DSI の呼び出しだけ。生成されたスタブ・スケルトンでは `NO_RESOURCES`
- `ORB_init` の ORB id がそのまま `ORBInitInfo._get_orb_id()` になる（`-ORBid` があればそちら）

## POA の範囲

`create_POA`（7種のポリシー）、`find_POA`（AdapterActivator 経由の生成を含む）、`destroy`、`activate_object(_with_id)`、`deactivate_object`、`servant_to_id/reference`、`id_to_servant/reference`、`reference_to_id/servant`、`create_reference(_with_id)`、デフォルトサーバント、`ServantActivator`・`ServantLocator`、`POAManager` の4状態、`PortableServer::Current`。スレッドポリシーは ORB_CTRL・SINGLE_THREAD・MAIN_THREAD（`orb.run()` か `perform_work()` のスレッドで実行）のすべてが使える。

`Servant._this()` は、そのサーバントの要求の実行中ならその要求のオブジェクトを、そうでなければ `_default_POA()`（最初に初期化した ORB の RootPOA）で `servant_to_reference` した参照を返す。

## AMI

`rustorb-idl -bpython -Wbami` で生成すると、スタブに `sendc_<op>(ami_handler, ...)`・`sendc_get_<attr>`・`sendc_set_<attr>` が付き、IDL の各インターフェースに `AMI_<I>Handler`（`<M>__POA.AMI_<I>Handler` がサーバントの基底）ができる。返事は ORB の返事用のスレッドで Handler の `<op>` に、例外は `<op>_excep(excep_holder)` に届く。`excep_holder` は `rustorb.Messaging.ExceptionHolder` で、`raise_exception()` で例外に戻す。タイムアウトは `rustorb.timeouts` のものがそのまま効く。設計と振る舞いは [ami.md](ami.md)、試験は `python/tests/test_ami.py`、相互接続は `interop/run-ami-probe.sh`。

```python
class Handler(Demo__POA.AMI_CalcHandler):
    def add(self, ami_return_val, carry): ...
    def add_excep(self, excep_holder):
        excep_holder.raise_exception()     # Demo.Busy や CORBA.TIMEOUT など

calc.sendc_add(handler_ref, 1, 2)          # 待たずに返る
```

## Interface Repository

標準の Python マッピングどおり、IFR の型とインターフェース（`Repository`、`InterfaceDef`、`OperationDef`、`DefinitionKind`、`StructMember` など）は `CORBA` モジュールにあり、スケルトンは `rustorb.CORBA__POA` にある。中身は rustorb-ifr が提供する IDL（`crates/rustorb-ifr/idl/InterfaceRepository.idl`）を `rustorb-idl -bpython` で生成した `rustorb/ir_idl.py`。

```python
repo = orb.resolve_initial_references("InterfaceRepository")._narrow(CORBA.Repository)
echo = repo.lookup_id("IDL:Demo/Echo:1.0")._narrow(CORBA.InterfaceDef)
for op in echo.describe_interface().operations: ...

idef = obj._get_interface()                      # サーバーの IFR にある InterfaceDef
op = idef.lookup("divide")._narrow(CORBA.OperationDef)
args = orb.create_operation_list(op)             # DII の NVList（値は未設定）
```

- **遅延読み込み**：生成コードは 3000 行ほどあり、読み込みに 20 ms 前後かかる（`import rustorb.CORBA` 全体の倍近く）。IFR を使わないプログラムが払わないように、`CORBA` と `CORBA__POA` の名前が見つからないとき（モジュールの `__getattr__`）に初めて読み込む。`CORBA.Repository` と書くだけで読み込まれ、`_get_interface()`・`create_operation_list()` も先に読み込む。`dir(CORBA)` には読み込むまで出ない
- **`StructMember`・`UnionMember`・`ValueMember`**：`ORB.create_struct_tc` などに渡すこれらのクラスは IFR の IDL の型なので、手書きのものをやめ、生成したクラスにした（IFR から受け取った値と同じクラスになる）。以前どおり `type_def`（`ValueMember` は `access` も）を省けるように、読み込んだあとで既定値を付ける。`create_*_tc` は生成クラスかどうかを読み込まずに判別する
- **`_get_interface()`**：暗黙の操作 `_interface` を送り、返ってきた参照を IFR のスタブ（`CORBA._objref_InterfaceDef` かその派生）で返す。サーバー側の `_interface` はコア（#306）が答えるので、Python のサーバントは何もしなくてよい。サーバーに IFR がなければ `INTF_REPOS`。クライアント自身の IFR に問い合わせ直すことはしない（コアと同じ）
- **`ORB.create_operation_list(oper)`**：`OperationDef` の `_get_params()` を1回呼び、引数ごとに `NamedValue(名前, Any(型, None), ARG_IN/ARG_OUT/ARG_INOUT)` を並べた `NVList` を返す。`in`・`inout` の値は `argument` に `Any` を入れ直してから `_create_request` に渡す。nil は `BAD_PARAM`
- omniORBpy 互換シムには、omniORBpy が IFR のスタブを置く `omniORB.ir_idl` がある（読み込むだけ）

## テスト

- `python/tests/test_orb.py`：同じプロセスにサーバー用とクライアント用の2つの ORB を作り、ループバックの TCP 越しに `InteropTest.idl` と `python/tests/idl/NativeTest.idl`（char の列、上限付きの型、fixed、再帰構造体、予約語の名前、boolean・char の判別子、`Object`）を呼ぶ。POA の各操作、servant manager、POAManager の状態、同一 ORB 内の呼び出しも確かめる。CI では `RUSTORB_REQUIRE_NATIVE=1` でネイティブモジュールと idl\_parser が必須
- `python/tests/test_dynany.py`：`rustorb.DynamicAny`（[dynany.md](dynany.md)）。生成コードの型の DynAny、valuetype の共有と循環、切り詰め
- `python/tests/test_dii.py`：DII と DSI（[dii-dsi.md](dii-dsi.md)）
- `python/tests/test_ifr.py`：IFR のスタブ、`_get_interface()`、`create_operation_list()`。rustorb-ifr のデーモン（`target/debug/rustorb-ifr`、`RUSTORB_IFR` で変えられる）を空いたポートで起動し、`crates/rustorb-ifr/tests/data` を読ませる。Python で書いた `Repository`（`CORBA__POA` のスケルトン）を IFR にしたサーバーと、IFR のないサーバーも使う。生成した `ir_idl.py` が最新かも確かめる
- `python/tests/test_pi.py`：Portable Interceptors（各点の順、サービスコンテキスト、PICurrent、`ForwardRequest`、IOR インターセプター、DII / DSI の引数、`Codec`）
- 相互接続：`interop/impls/rustorbpy`（omniORBpy のクライアント・サーバーの import を替えただけのもの）を、omniORB C++・omniORBpy・rustorb（Rust）とすべての組み合わせで、omniNames と rustorb-names の両方、GIOP 1.1 でも回す
- POA プローブ・naming check・wire probe：`interop/impls/rustorbpy` の `poa_probe_server.py` と `naming_check.py`（omniORBpy のものの import を替え、servant manager と AdapterActivator はサーバントのまま渡す）で `run-poa-probe.sh`・`run-naming-check.sh`（omniNames と rustorb-names）・`run-wire-probe.sh` を回し、Rust と同じ期待出力と一致する

## 残り

- omniORBpy 互換シム（`from omniORB import ...`、別パッケージ）。対象 API は OpenRTM-aist-Python の利用箇所から決める（M5 の後）
