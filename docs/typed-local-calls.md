# 同一プロセスで生成コードの型のまま呼ぶ（#210）

Dec 4, 2026 · @ysuga · 速度の改善（[perf-plan.md](perf-plan.md)、#203）の段 4 の D

同じプロセスのサーバントへの呼び出しで、引数と結果を CDR にせず、Rust の生成コードの型のままサーバントのメソッドを呼ぶ。今は #209 の近道（[colocated-calls.md](colocated-calls.md)）で GIOP は通らないが、引数を CDR の本体に書き、サーバント側で読み、結果も同じ往復をする。

## 今の値

Linux の実機（i7-8700K、LTO の後）で、同一プロセスの呼び出し：

| | rustorb | omniORB C++ |
| --- | ---: | ---: |
| ping | 0.64 µs | 0.06 µs |
| any | 3.9 µs | 0.24 µs |
| struct 100 個 | 29 µs | 4.3 µs |

struct 100 個の差の大半は、引数と結果を CDR に書いて読み直すこと（文字列 200 個の確保を含む）。omniORB の同一プロセスの呼び出しは、引数をそのままサーバントに渡している（外から見た値。ソースは読んでいない）。

## 形

### 呼び出しの記録を渡す

スタブは、操作ごとに生成した「呼び出しの記録」（`ping::Call` のような構造体。in 引数と、結果を入れる場所）を作り、core に `&mut dyn Any` として渡す。core は #209 の近道と同じ条件（ORB_CTRL_MODEL、マネージャーが active、サーバーのインターセプターなし）を確かめ、サーバントを探し（サーバントマネージャー、`PoaCurrent`、`ObjectGuard` も今の `run_servant` と同じ）、サーバントの新しいメソッドに記録を渡す。

```rust
// rustorb-core の Servant（既定は「できない」）
fn call_typed(&self, operation: &str, call: &mut dyn Any) -> Result<bool, SystemException> {
    Ok(false)
}
```

生成するスケルトン（`TargetPoa<T>`）は、操作名で分けて記録を `downcast_mut` し、`self.0.ping()` のように生成したトレイトのメソッドを呼んで、結果を記録に入れる。記録の型は操作ごとの具体的な型（ジェネリックでない）なので、スタブ側の型とスケルトン側の型が一致したときだけ通る。一致しなければ `false` を返し、スタブは今の経路（#209 の近道か、その先の一般の経路）で呼ぶ。

- **確保なし**：記録はスタブの中のスタックに置く。`Arc` も `Box` も作らない
- **他言語**：C++・Java・Python などのスタブは記録を作らないので、今までどおり（#209 の近道まで）
- **in 引数**：`Any` は `'static` の型しか持てないので、記録は in 引数を借用ではなくポインタ（`*const T`）で持つ。スケルトンは呼び出しの間だけそれを参照に戻す（`unsafe` はこの 1 か所。スタブの呼び出しの中で生きている値を指すので、呼び出しの間は正しい）。代わりに in 引数を複製して持たせる形は、struct 100 個では今の CDR の往復と変わらない
- **out・inout・戻り値**：記録の中の `Option<Result<T, SystemException>>` にスケルトンが入れ、スタブがそれを返す
- **ユーザー例外**：生成したメソッドが返す例外の型のまま記録に入れる
- **システム例外・`LOCATION_FORWARD`**：サーバントを探す所までで起きたものは、core が今の近道と同じく返す（転送なら一般の経路で次の参照へ）

### core の入口

```rust
impl ObjectRef {
    /// 同じプロセスのサーバントを、`call` を記録として生成コードの型のまま呼ぶ。
    /// できないとき（条件が合わない、サーバントが記録の型を知らない）は Ok(false)。
    pub fn call_typed(&self, operation: &str, call: &mut dyn Any) -> Result<bool, SystemException>;
}
```

`call_typed` は、参照が同じ ORB のサーバーを指すか（`local_server`）、#209 の近道の条件、`Ticket`（ORB の停止が待つ）、POA とマネージャーの `Activity`、`ObjectGuard`、`PoaCurrent` を今の `call_direct` と同じに扱う。クライアントのインターセプターがあるときは使わない（インターセプターに要求の内容を見せる経路がないため、今の経路にする）。

### 生成コード（rustorb-idl の Rust のバックエンド）

- 操作ごとに `pub struct <op>Call { in 引数のポインタ, ret: Option<Result<戻り値と out, 例外>> }` を生成する（`#[doc(hidden)]`）
- スタブ：`if self.0.call_typed("ping", &mut call)? { return call.ret.take().unwrap(); }`、続けて今のコード
- スケルトン：`Servant::call_typed` を実装する
- 生成するコードのほかの部分と、生成されたコードを使う側の API は変えない

## 進め方

1. rustorb-core に `Servant::call_typed`（既定は `false`）と `ObjectRef::call_typed` を足す。テストは手で書いたスケルトンで
2. rustorb-idl の Rust のバックエンドで記録とスタブ・スケルトンを生成する。rustorb-idl のテスト（生成コードのコンパイルと実行）
3. rustorb-idl をリリースし、rustorb の `tools/rustorb-idl.txt` の版を上げ、生成済みのコード（例、interop、ベンチ）を作り直す
4. 同一プロセスの ping・any・struct 100 個を測る。目安は ping 0.1 µs 以下

例外、`_this`、サーバントの非活性化と同時の呼び出し、POA の破棄と同時の呼び出し、サーバントマネージャー、`PoaCurrent` は、1 と 2 のテストで確かめる。

## 結果（#254・#255、rustorb-idl 0.7.0）

Linux の実機（Intel Core i7-8700K）で `rustorb-bench inproc` の p50。前は #254 の前の main、後は #255 の後の main。大きさは各ケースの既定。

| ケース | 前 | 後 |
| --- | ---: | ---: |
| ping | 0.63 µs | 0.27 µs |
| long | 0.69 µs | 0.27 µs |
| string | 0.93 µs | 0.27 µs |
| octets | 0.76 µs | 0.28 µs |
| samples | 0.72 µs | 0.28 µs |
| any | 4.7 µs | 0.75 µs |

目安の 0.1 µs には届かなかった。CDR を通らなくなり、引数の大きさや型による差はほぼ消えた。残りは型と関係のない 1 回あたりの仕事（命令数で約 1100、ベンチの時刻の読み取りを含む）。

- 型のままの経路だけで 0.63 → 0.43 µs
- #254 で、参照が一度見つけたサーバント側（サーバー、POA、ObjectId）を覚えるようにし（0.36 µs）、オブジェクトごとの実行中の数をロックなしの数にし（0.30 µs、TCP の upcall にも効く）、POA マネージャーの状態とフォワードの確認からロックを外した（0.27 µs）

まだ残っているのは、シャットダウンを待つための数（`Ticket`）、POA と POA マネージャーの活動の数、`PoaCurrent`、パニックの捕捉、`Arc` の複製。どれも CORBA の約束（`deactivate` や `destroy` の完了待ち、`PoaCurrent`）のためで、ここで区切る。

## 決めること

- in 引数をポインタで渡す `unsafe` を生成コードに置いてよいか（置かないなら in 引数を複製する形になり、大きな引数では効かない）
- クライアントのインターセプターがあるとき、型のままの経路を使わない（今の経路に戻す）でよいか
