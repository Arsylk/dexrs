.class public final Ly6;
.super Ld;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"

# interfaces
.implements Lc6;


# static fields
.field public static final c:Ly6;


# direct methods
.method static constructor <clinit>()V
    .registers 2

    .line 1
    new-instance v0, Ly6;

    .line 2
    .line 3
    sget-object v1, Lh1;->d:Lh1;

    .line 4
    .line 5
    invoke-direct {v0, v1}, Ld;-><init>(Lk1;)V

    .line 6
    .line 7
    .line 8
    sput-object v0, Ly6;->c:Ly6;

    .line 9
    .line 10
    return-void
.end method


# virtual methods
.method public final a()Z
    .registers 1

    .line 1
    const/4 p0, 0x1

    .line 2
    return p0
.end method

.method public final c(ZZLe6;)Lo3;
    .registers 4

    .line 1
    sget-object p0, Lz6;->b:Lz6;

    .line 2
    .line 3
    return-object p0
.end method

.method public final d()Ljava/util/concurrent/CancellationException;
    .registers 2

    .line 1
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 2
    .line 3
    const-string v0, "This job is always active"

    .line 4
    .line 5
    invoke-direct {p0, v0}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 6
    .line 7
    .line 8
    throw p0
.end method

.method public final e(Ln8;)Ljava/lang/Object;
    .registers 2

    .line 1
    new-instance p0, Ljava/lang/UnsupportedOperationException;

    .line 2
    .line 3
    const-string p1, "This job is always active"

    .line 4
    .line 5
    invoke-direct {p0, p1}, Ljava/lang/UnsupportedOperationException;-><init>(Ljava/lang/String;)V

    .line 6
    .line 7
    .line 8
    throw p0
.end method

.method public final m(Lc;)Lh0;
    .registers 2

    .line 1
    sget-object p0, Lz6;->b:Lz6;

    .line 2
    .line 3
    return-object p0
.end method

.method public final start()Z
    .registers 1

    .line 1
    const/4 p0, 0x0

    .line 2
    return p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 1

    .line 1
    const-string p0, "NonCancellable"

    .line 2
    .line 3
    return-object p0
.end method
