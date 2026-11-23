.class public final Ly3;
.super La4;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"


# instance fields
.field public final d:Lz;

.field public final synthetic e:Lc4;


# direct methods
.method public constructor <init>(Lc4;JLz;)V
    .registers 5

    .line 1
    iput-object p1, p0, Ly3;->e:Lc4;

    .line 2
    .line 3
    invoke-direct {p0, p2, p3}, La4;-><init>(J)V

    .line 4
    .line 5
    .line 6
    iput-object p4, p0, Ly3;->d:Lz;

    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final run()V
    .registers 5

    .line 1
    iget-object v0, p0, Ly3;->d:Lz;

    .line 2
    .line 3
    iget-object v1, v0, Lz;->d:Lf1;

    .line 4
    .line 5
    instance-of v2, v1, Lk3;

    .line 6
    .line 7
    const/4 v3, 0x0

    .line 8
    if-eqz v2, :cond_0

    .line 9
    .line 10
    check-cast v1, Lk3;

    .line 11
    .line 12
    goto :goto_0

    .line 13
    :cond_0
    move-object v1, v3

    .line 14
    :goto_0
    if-eqz v1, :cond_1

    .line 15
    .line 16
    iget-object v1, v1, Lk3;->d:Lo1;

    .line 17
    .line 18
    goto :goto_1

    .line 19
    :cond_1
    move-object v1, v3

    .line 20
    :goto_1
    iget-object p0, p0, Ly3;->e:Lc4;

    .line 21
    .line 22
    if-ne v1, p0, :cond_2

    .line 23
    .line 24
    const/4 p0, 0x4

    .line 25
    goto :goto_2

    .line 26
    :cond_2
    iget p0, v0, Lm3;->c:I

    .line 27
    .line 28
    :goto_2
    sget-object v1, Lc9;->a:Lc9;

    .line 29
    .line 30
    invoke-virtual {v0, v1, p0, v3}, Lz;->A(Ljava/lang/Object;ILq7;)V

    .line 31
    .line 32
    .line 33
    return-void
.end method

.method public final toString()Ljava/lang/String;
    .registers 3

    .line 1
    new-instance v0, Ljava/lang/StringBuilder;

    .line 2
    .line 3
    invoke-super {p0}, La4;->toString()Ljava/lang/String;

    .line 4
    .line 5
    .line 6
    move-result-object v1

    .line 7
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 8
    .line 9
    .line 10
    iget-object p0, p0, Ly3;->d:Lz;

    .line 11
    .line 12
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 13
    .line 14
    .line 15
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 16
    .line 17
    .line 18
    move-result-object p0

    .line 19
    return-object p0
.end method
