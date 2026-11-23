.class public final Lw8;
.super Lt7;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"

# interfaces
.implements Ljava/lang/Runnable;


# instance fields
.field public final f:S


# direct methods
.method public constructor <init>(JLx8;)V
    .registers 5

    .line 1
    iget-object v0, p3, Lg1;->c:Ll1;

    .line 2
    .line 3
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 4
    .line 5
    .line 6
    invoke-direct {p0, p3, v0}, Lt7;-><init>(Lf1;Ll1;)V

    .line 7
    .line 8
    .line 9
    long-to-int p1, p1

    .line 10
    iput-short p1, p0, Lw8;->f:S

    .line 11
    .line 12
    return-void
.end method


# virtual methods
.method public final I()Ljava/lang/String;
    .registers 4

    .line 1
    new-instance v0, Ljava/lang/StringBuilder;

    .line 2
    .line 3
    invoke-super {p0}, Lc;->I()Ljava/lang/String;

    .line 4
    .line 5
    .line 6
    move-result-object v1

    .line 7
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 8
    .line 9
    .line 10
    const-string v1, "(timeMillis="

    .line 11
    .line 12
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 13
    .line 14
    .line 15
    iget-short p0, p0, Lw8;->f:S

    .line 16
    .line 17
    int-to-long v1, p0

    .line 18
    invoke-virtual {v0, v1, v2}, Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;

    .line 19
    .line 20
    .line 21
    const/16 p0, 0x29

    .line 22
    .line 23
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 24
    .line 25
    .line 26
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 27
    .line 28
    .line 29
    move-result-object p0

    .line 30
    return-object p0
.end method

.method public final run()V
    .registers 5

    .line 1
    iget-short v0, p0, Lw8;->f:S

    .line 2
    .line 3
    int-to-long v0, v0

    .line 4
    iget-object v2, p0, Lc;->d:Ll1;

    .line 5
    .line 6
    invoke-static {v2}, Ly8;->c(Ll1;)Lh3;

    .line 7
    .line 8
    .line 9
    new-instance v2, Ljava/lang/StringBuilder;

    .line 10
    .line 11
    const-string v3, "Timed out waiting for "

    .line 12
    .line 13
    invoke-direct {v2, v3}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 14
    .line 15
    .line 16
    invoke-virtual {v2, v0, v1}, Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;

    .line 17
    .line 18
    .line 19
    const-string v0, " ms"

    .line 20
    .line 21
    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 22
    .line 23
    .line 24
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 25
    .line 26
    .line 27
    move-result-object v0

    .line 28
    new-instance v1, Lv8;

    .line 29
    .line 30
    invoke-direct {v1, v0, p0}, Lv8;-><init>(Ljava/lang/String;Lw8;)V

    .line 31
    .line 32
    .line 33
    invoke-virtual {p0, v1}, Lj6;->u(Ljava/lang/Object;)Z

    .line 34
    .line 35
    .line 36
    return-void
.end method
