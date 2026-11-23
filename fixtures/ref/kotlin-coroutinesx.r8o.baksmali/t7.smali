.class public Lt7;
.super Lc;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"

# interfaces
.implements Ly1;


# instance fields
.field public final e:Lf1;


# direct methods
.method public constructor <init>(Lf1;Ll1;)V
    .registers 4

    .line 1
    const/4 v0, 0x1

    .line 2
    invoke-direct {p0, p2, v0}, Lc;-><init>(Ll1;Z)V

    .line 3
    .line 4
    .line 5
    iput-object p1, p0, Lt7;->e:Lf1;

    .line 6
    .line 7
    return-void
.end method


# virtual methods
.method public final G()Z
    .registers 1

    .line 1
    const/4 p0, 0x1

    .line 2
    return p0
.end method

.method public W()V
    .registers 1

    .line 1
    return-void
.end method

.method public final f()Ly1;
    .registers 2

    .line 1
    iget-object p0, p0, Lt7;->e:Lf1;

    .line 2
    .line 3
    instance-of v0, p0, Ly1;

    .line 4
    .line 5
    if-eqz v0, :cond_0

    .line 6
    .line 7
    check-cast p0, Ly1;

    .line 8
    .line 9
    return-object p0

    .line 10
    :cond_0
    const/4 p0, 0x0

    .line 11
    return-object p0
.end method

.method public final p()Ljava/lang/StackTraceElement;
    .registers 1

    .line 1
    const/4 p0, 0x0

    .line 2
    return-object p0
.end method

.method public s(Ljava/lang/Object;)V
    .registers 3

    .line 1
    iget-object p0, p0, Lt7;->e:Lf1;

    .line 2
    .line 3
    invoke-static {p0}, Ly8;->g(Lf1;)Lf1;

    .line 4
    .line 5
    .line 6
    move-result-object v0

    .line 7
    invoke-static {p0, p1}, Ly8;->i(Lf1;Ljava/lang/Object;)Ljava/lang/Object;

    .line 8
    .line 9
    .line 10
    move-result-object p0

    .line 11
    invoke-static {v0, p0}, Lc3;->g(Lf1;Ljava/lang/Object;)V

    .line 12
    .line 13
    .line 14
    return-void
.end method

.method public t(Ljava/lang/Object;)V
    .registers 2

    .line 1
    iget-object p0, p0, Lt7;->e:Lf1;

    .line 2
    .line 3
    invoke-static {p0, p1}, Ly8;->i(Lf1;Ljava/lang/Object;)Ljava/lang/Object;

    .line 4
    .line 5
    .line 6
    move-result-object p1

    .line 7
    invoke-interface {p0, p1}, Lf1;->j(Ljava/lang/Object;)V

    .line 8
    .line 9
    .line 10
    return-void
.end method
