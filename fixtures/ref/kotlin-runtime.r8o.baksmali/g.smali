.class public abstract Lg;
.super Ld;
.source "r8-map-id-b26b19b476e95be215f0c9f7b2777af314c81f144691c3a22101da79eef04d74"


# instance fields
.field public final b:Li;

.field public transient c:Lf;


# direct methods
.method public constructor <init>(Lf;)V
    .registers 3

    .line 1
    if-eqz p1, :cond_0

    .line 2
    .line 3
    invoke-interface {p1}, Lf;->b()Li;

    .line 4
    .line 5
    .line 6
    move-result-object v0

    .line 7
    goto :goto_0

    .line 8
    :cond_0
    const/4 v0, 0x0

    .line 9
    :goto_0
    invoke-direct {p0, p1, v0}, Lg;-><init>(Lf;Li;)V

    .line 10
    .line 11
    .line 12
    return-void
.end method

.method public constructor <init>(Lf;Li;)V
    .registers 3

    .line 13
    invoke-direct {p0, p1}, Ld;-><init>(Lf;)V

    .line 14
    iput-object p2, p0, Lg;->b:Li;

    return-void
.end method


# virtual methods
.method public final b()Li;
    .registers 1

    .line 1
    iget-object p0, p0, Lg;->b:Li;

    .line 2
    .line 3
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 4
    .line 5
    .line 6
    return-object p0
.end method

.method public final h()V
    .registers 2

    .line 1
    iget-object v0, p0, Lg;->c:Lf;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    if-eq v0, p0, :cond_0

    .line 6
    .line 7
    iget-object p0, p0, Lg;->b:Li;

    .line 8
    .line 9
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 10
    .line 11
    .line 12
    sget-object v0, Lh;->b:Lh;

    .line 13
    .line 14
    invoke-interface {p0, v0}, Li;->a(Lh;)Lb1;

    .line 15
    .line 16
    .line 17
    move-result-object p0

    .line 18
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 19
    .line 20
    .line 21
    new-instance p0, Ljava/lang/ClassCastException;

    .line 22
    .line 23
    invoke-direct {p0}, Ljava/lang/ClassCastException;-><init>()V

    .line 24
    .line 25
    .line 26
    throw p0

    .line 27
    :cond_0
    sget-object v0, Le;->a:Le;

    .line 28
    .line 29
    iput-object v0, p0, Lg;->c:Lf;

    .line 30
    .line 31
    return-void
.end method
