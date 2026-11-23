.class public final Lo7;
.super Lf6;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"


# instance fields
.field public final f:Lz;


# direct methods
.method public constructor <init>(Lz;)V
    .registers 2

    .line 1
    invoke-direct {p0}, Lo6;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lo7;->f:Lz;

    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final m()Z
    .registers 1

    .line 1
    const/4 p0, 0x0

    .line 2
    return p0
.end method

.method public final n(Ljava/lang/Throwable;)V
    .registers 2

    .line 1
    iget-object p0, p0, Lo7;->f:Lz;

    .line 2
    .line 3
    sget-object p1, Lc9;->a:Lc9;

    .line 4
    .line 5
    invoke-virtual {p0, p1}, Lz;->j(Ljava/lang/Object;)V

    .line 6
    .line 7
    .line 8
    return-void
.end method
