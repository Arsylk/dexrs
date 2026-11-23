.class public final Lw;
.super Ld;
.source "r8-map-id-8c074b789b7d2bfb16a7197b0d1113ef9fd18f3f9cbf097ae645cffd76a73e8a"


# instance fields
.field public b:B

.field public final synthetic c:Lq;


# direct methods
.method public constructor <init>(Ls0;Lq;)V
    .registers 3

    .line 1
    iput-object p2, p0, Lw;->c:Lq;

    .line 2
    .line 3
    invoke-direct {p0, p1}, Ld;-><init>(Lf;)V

    .line 4
    .line 5
    .line 6
    iget-object p0, p1, Ls0;->a:Li;

    .line 7
    .line 8
    sget-object p1, Ll;->a:Ll;

    .line 9
    .line 10
    if-ne p0, p1, :cond_0

    .line 11
    .line 12
    return-void

    .line 13
    :cond_0
    new-instance p0, Ljava/lang/IllegalArgumentException;

    .line 14
    .line 15
    const-string p1, "Coroutines with restricted suspension must have EmptyCoroutineContext"

    .line 16
    .line 17
    invoke-direct {p0, p1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    .line 18
    .line 19
    .line 20
    throw p0
.end method


# virtual methods
.method public final b()Li;
    .registers 1

    .line 1
    sget-object p0, Ll;->a:Ll;

    .line 2
    .line 3
    return-object p0
.end method

.method public final g(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    .line 1
    iget-byte v0, p0, Lw;->b:B

    .line 2
    .line 3
    const/4 v1, 0x1

    .line 4
    if-eqz v0, :cond_1

    .line 5
    .line 6
    if-ne v0, v1, :cond_0

    .line 7
    .line 8
    const/4 v0, 0x2

    .line 9
    iput-byte v0, p0, Lw;->b:B

    .line 10
    .line 11
    invoke-static {p1}, Lv;->f(Ljava/lang/Object;)V

    .line 12
    .line 13
    .line 14
    return-object p1

    .line 15
    :cond_0
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 16
    .line 17
    const-string p1, "This coroutine had already completed"

    .line 18
    .line 19
    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 20
    .line 21
    .line 22
    throw p0

    .line 23
    :cond_1
    iput-byte v1, p0, Lw;->b:B

    .line 24
    .line 25
    invoke-static {p1}, Lv;->f(Ljava/lang/Object;)V

    .line 26
    .line 27
    .line 28
    iget-object p1, p0, Lw;->c:Lq;

    .line 29
    .line 30
    invoke-static {p1}, Lc;->a(Ljava/lang/Object;)V

    .line 31
    .line 32
    .line 33
    invoke-interface {p1, p0}, Lq;->e(Ljava/lang/Object;)Ljava/lang/Object;

    .line 34
    .line 35
    .line 36
    move-result-object p0

    .line 37
    return-object p0
.end method
