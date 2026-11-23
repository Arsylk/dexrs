.class public abstract Ld;
.super La;
.source "r8-map-id-3a9608421780c6214a00d293461f042fc8e04e74ab211a8b734684faa6908310"


# instance fields
.field public final b:Lt;

.field public transient c:Lc;


# direct methods
.method public constructor <init>(Lc;)V
    .registers 3

    .line 1
    if-eqz p1, :cond_0

    .line 2
    .line 3
    invoke-interface {p1}, Lc;->b()Lt;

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
    invoke-direct {p0, p1}, La;-><init>(Lc;)V

    .line 10
    .line 11
    .line 12
    iput-object v0, p0, Ld;->b:Lt;

    .line 13
    .line 14
    return-void
.end method


# virtual methods
.method public final b()Lt;
    .registers 1

    .line 1
    iget-object p0, p0, Ld;->b:Lt;

    .line 2
    .line 3
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 4
    .line 5
    .line 6
    return-object p0
.end method

.method public final i()V
    .registers 2

    .line 1
    iget-object v0, p0, Ld;->c:Lc;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    if-eq v0, p0, :cond_0

    .line 6
    .line 7
    iget-object p0, p0, Ld;->b:Lt;

    .line 8
    .line 9
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 10
    .line 11
    .line 12
    const/4 p0, 0x0

    .line 13
    throw p0

    .line 14
    :cond_0
    sget-object v0, Lb;->a:Lb;

    .line 15
    .line 16
    iput-object v0, p0, Ld;->c:Lc;

    .line 17
    .line 18
    return-void
.end method
