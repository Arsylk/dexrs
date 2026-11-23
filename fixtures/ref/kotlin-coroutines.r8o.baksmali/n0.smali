.class public abstract Ln0;
.super La;
.source "r8-map-id-3a9608421780c6214a00d293461f042fc8e04e74ab211a8b734684faa6908310"


# direct methods
.method public constructor <init>(Lc;)V
    .registers 2

    .line 1
    invoke-direct {p0, p1}, La;-><init>(Lc;)V

    .line 2
    .line 3
    .line 4
    if-eqz p1, :cond_0

    .line 5
    .line 6
    invoke-interface {p1}, Lc;->b()Lt;

    .line 7
    .line 8
    .line 9
    move-result-object p0

    .line 10
    sget-object p1, Lt;->a:Lt;

    .line 11
    .line 12
    if-eq p0, p1, :cond_0

    .line 13
    .line 14
    new-instance p0, Ljava/lang/IllegalArgumentException;

    .line 15
    .line 16
    const-string p1, "Coroutines with restricted suspension must have EmptyCoroutineContext"

    .line 17
    .line 18
    invoke-direct {p0, p1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    .line 19
    .line 20
    .line 21
    throw p0

    .line 22
    :cond_0
    return-void
.end method


# virtual methods
.method public final b()Lt;
    .registers 1

    .line 1
    sget-object p0, Lt;->a:Lt;

    .line 2
    .line 3
    return-object p0
.end method
