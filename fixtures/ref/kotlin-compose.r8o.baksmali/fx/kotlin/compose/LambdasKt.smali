.class public final Lfx/kotlin/compose/LambdasKt;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0008\n\u0002\u0018\u0002\n\u0002\u0008\u0003\u001a\u000f\u0010\u0001\u001a\u00020\u0000H\u0007\u00a2\u0006\u0004\u0008\u0001\u0010\u0002\u001a\u000f\u0010\u0003\u001a\u00020\u0000H\u0007\u00a2\u0006\u0004\u0008\u0003\u0010\u0002"
    }
    d2 = {
        "Ld1;",
        "Singletons",
        "(Lu0;I)V",
        "Other"
    }
    k = 0x2
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# direct methods
.method public static final Other(Lu0;I)V
    .registers 5

    .line 1
    check-cast p0, Lx0;

    .line 2
    .line 3
    const v0, 0x397fe045

    .line 4
    .line 5
    .line 6
    invoke-virtual {p0, v0}, Lx0;->D(I)Lx0;

    .line 7
    .line 8
    .line 9
    if-nez p1, :cond_0

    .line 10
    .line 11
    invoke-virtual {p0}, Lx0;->p()Z

    .line 12
    .line 13
    .line 14
    move-result v0

    .line 15
    if-eqz v0, :cond_0

    .line 16
    .line 17
    invoke-virtual {p0}, Lx0;->w()V

    .line 18
    .line 19
    .line 20
    goto :goto_0

    .line 21
    :cond_0
    sget-object v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->INSTANCE:Lfx/kotlin/compose/ComposableSingletons$LambdasKt;

    .line 22
    .line 23
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 24
    .line 25
    .line 26
    sget-object v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->b:Le0;

    .line 27
    .line 28
    const/16 v1, 0x36

    .line 29
    .line 30
    const-string v2, "two"

    .line 31
    .line 32
    invoke-static {v2, v0, p0, v1}, Lfx/kotlin/compose/ComposeKt;->Card(Ljava/lang/String;Lu1;Lu0;I)V

    .line 33
    .line 34
    .line 35
    :goto_0
    invoke-virtual {p0}, Lx0;->k()Lo5;

    .line 36
    .line 37
    .line 38
    move-result-object p0

    .line 39
    if-eqz p0, :cond_1

    .line 40
    .line 41
    new-instance v0, Lk0;

    .line 42
    .line 43
    const/4 v1, 0x2

    .line 44
    invoke-direct {v0, p1, v1}, Lk0;-><init>(IB)V

    .line 45
    .line 46
    .line 47
    iput-object v0, p0, Lo5;->d:Lu1;

    .line 48
    .line 49
    :cond_1
    return-void
.end method

.method public static final Singletons(Lu0;I)V
    .registers 5

    .line 1
    check-cast p0, Lx0;

    .line 2
    .line 3
    const v0, 0x1f68cc19

    .line 4
    .line 5
    .line 6
    invoke-virtual {p0, v0}, Lx0;->D(I)Lx0;

    .line 7
    .line 8
    .line 9
    if-nez p1, :cond_0

    .line 10
    .line 11
    invoke-virtual {p0}, Lx0;->p()Z

    .line 12
    .line 13
    .line 14
    move-result v0

    .line 15
    if-eqz v0, :cond_0

    .line 16
    .line 17
    invoke-virtual {p0}, Lx0;->w()V

    .line 18
    .line 19
    .line 20
    goto :goto_0

    .line 21
    :cond_0
    sget-object v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->INSTANCE:Lfx/kotlin/compose/ComposableSingletons$LambdasKt;

    .line 22
    .line 23
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 24
    .line 25
    .line 26
    sget-object v0, Lfx/kotlin/compose/ComposableSingletons$LambdasKt;->a:Le0;

    .line 27
    .line 28
    const/16 v1, 0x36

    .line 29
    .line 30
    const-string v2, "one"

    .line 31
    .line 32
    invoke-static {v2, v0, p0, v1}, Lfx/kotlin/compose/ComposeKt;->Card(Ljava/lang/String;Lu1;Lu0;I)V

    .line 33
    .line 34
    .line 35
    const/4 v0, 0x0

    .line 36
    invoke-static {p0, v0}, Lfx/kotlin/compose/LambdasKt;->Other(Lu0;I)V

    .line 37
    .line 38
    .line 39
    :goto_0
    invoke-virtual {p0}, Lx0;->k()Lo5;

    .line 40
    .line 41
    .line 42
    move-result-object p0

    .line 43
    if-eqz p0, :cond_1

    .line 44
    .line 45
    new-instance v0, Lk0;

    .line 46
    .line 47
    const/4 v1, 0x3

    .line 48
    invoke-direct {v0, p1, v1}, Lk0;-><init>(IB)V

    .line 49
    .line 50
    .line 51
    iput-object v0, p0, Lo5;->d:Lu1;

    .line 52
    .line 53
    :cond_1
    return-void
.end method
