.class public abstract Lx3;
.super Lo1;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"


# static fields
.field public static final synthetic g:I


# instance fields
.field public d:J

.field public e:Z

.field public f:Lg;


# virtual methods
.method public final o(Z)V
    .registers 6

    .line 1
    iget-wide v0, p0, Lx3;->d:J

    .line 2
    .line 3
    if-eqz p1, :cond_0

    .line 4
    .line 5
    const-wide v2, 0x100000000L

    .line 6
    .line 7
    .line 8
    .line 9
    .line 10
    goto :goto_0

    .line 11
    :cond_0
    const-wide/16 v2, 0x1

    .line 12
    .line 13
    :goto_0
    sub-long/2addr v0, v2

    .line 14
    iput-wide v0, p0, Lx3;->d:J

    .line 15
    .line 16
    const-wide/16 v2, 0x0

    .line 17
    .line 18
    cmp-long p1, v0, v2

    .line 19
    .line 20
    if-gtz p1, :cond_1

    .line 21
    .line 22
    sget-boolean p1, La3;->a:Z

    .line 23
    .line 24
    iget-boolean p1, p0, Lx3;->e:Z

    .line 25
    .line 26
    if-eqz p1, :cond_1

    .line 27
    .line 28
    invoke-virtual {p0}, Lx3;->shutdown()V

    .line 29
    .line 30
    .line 31
    :cond_1
    return-void
.end method

.method public final p(Lm3;)V
    .registers 3

    .line 1
    iget-object v0, p0, Lx3;->f:Lg;

    .line 2
    .line 3
    if-nez v0, :cond_0

    .line 4
    .line 5
    new-instance v0, Lg;

    .line 6
    .line 7
    invoke-direct {v0}, Lg;-><init>()V

    .line 8
    .line 9
    .line 10
    iput-object v0, p0, Lx3;->f:Lg;

    .line 11
    .line 12
    :cond_0
    invoke-virtual {v0, p1}, Lg;->addLast(Ljava/lang/Object;)V

    .line 13
    .line 14
    .line 15
    return-void
.end method

.method public final q(Z)V
    .registers 6

    .line 1
    iget-wide v0, p0, Lx3;->d:J

    .line 2
    .line 3
    if-eqz p1, :cond_0

    .line 4
    .line 5
    const-wide v2, 0x100000000L

    .line 6
    .line 7
    .line 8
    .line 9
    .line 10
    goto :goto_0

    .line 11
    :cond_0
    const-wide/16 v2, 0x1

    .line 12
    .line 13
    :goto_0
    add-long/2addr v2, v0

    .line 14
    iput-wide v2, p0, Lx3;->d:J

    .line 15
    .line 16
    if-nez p1, :cond_1

    .line 17
    .line 18
    const/4 p1, 0x1

    .line 19
    iput-boolean p1, p0, Lx3;->e:Z

    .line 20
    .line 21
    :cond_1
    return-void
.end method

.method public abstract r()J
.end method

.method public final s()Z
    .registers 3

    .line 1
    iget-object p0, p0, Lx3;->f:Lg;

    .line 2
    .line 3
    const/4 v0, 0x0

    .line 4
    if-nez p0, :cond_0

    .line 5
    .line 6
    return v0

    .line 7
    :cond_0
    invoke-virtual {p0}, Lg;->isEmpty()Z

    .line 8
    .line 9
    .line 10
    move-result v1

    .line 11
    if-eqz v1, :cond_1

    .line 12
    .line 13
    const/4 p0, 0x0

    .line 14
    goto :goto_0

    .line 15
    :cond_1
    invoke-virtual {p0}, Lg;->removeFirst()Ljava/lang/Object;

    .line 16
    .line 17
    .line 18
    move-result-object p0

    .line 19
    :goto_0
    check-cast p0, Lm3;

    .line 20
    .line 21
    if-nez p0, :cond_2

    .line 22
    .line 23
    return v0

    .line 24
    :cond_2
    invoke-virtual {p0}, Lm3;->run()V

    .line 25
    .line 26
    .line 27
    const/4 p0, 0x1

    .line 28
    return p0
.end method

.method public abstract shutdown()V
.end method
