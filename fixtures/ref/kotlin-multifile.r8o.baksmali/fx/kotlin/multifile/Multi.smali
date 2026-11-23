.class public final Lfx/kotlin/multifile/Multi;
.super Ljava/lang/Object;


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "fx/kotlin/multifile/Multi__PartAKt",
        "fx/kotlin/multifile/Multi__PartBKt"
    }
    k = 0x4
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# static fields
.field public static final PART_A:Ljava/lang/String; = "a"


# direct methods
.method public static final getHits()I
    .registers 1

    .line 1
    invoke-static {}, Lfx/kotlin/multifile/Multi__PartAKt;->getHits()I

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    return v0
.end method

.method public static final getInitials(Ljava/lang/String;)Ljava/lang/String;
    .registers 1

    .line 1
    invoke-static {p0}, Lfx/kotlin/multifile/Multi__PartAKt;->getInitials(Ljava/lang/String;)Ljava/lang/String;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method

.method public static final getLastName()Ljava/lang/String;
    .registers 1

    .line 1
    invoke-static {}, Lfx/kotlin/multifile/Multi__PartBKt;->getLastName()Ljava/lang/String;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    return-object v0
.end method

.method public static final getLazyValue()Ljava/lang/String;
    .registers 1

    .line 1
    invoke-static {}, Lfx/kotlin/multifile/Multi__PartBKt;->getLazyValue()Ljava/lang/String;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    return-object v0
.end method

.method public static final getTwice()I
    .registers 1

    .line 1
    invoke-static {}, Lfx/kotlin/multifile/Multi__PartBKt;->getTwice()I

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    return v0
.end method

.method public static final join(Ljava/lang/String;)Ljava/lang/String;
    .registers 1

    .line 1
    invoke-static {p0}, Lfx/kotlin/multifile/Multi__PartBKt;->join(Ljava/lang/String;)Ljava/lang/String;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method

.method public static final join(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    .registers 2

    .line 6
    invoke-static {p0, p1}, Lfx/kotlin/multifile/Multi__PartBKt;->join(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static final join(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    .registers 3

    .line 7
    invoke-static {p0, p1, p2}, Lfx/kotlin/multifile/Multi__PartBKt;->join(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static synthetic join$default(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ILjava/lang/Object;)Ljava/lang/String;
    .registers 5

    .line 1
    invoke-static {p0, p1, p2, p3, p4}, Lfx/kotlin/multifile/Multi__PartBKt;->join$default(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ILjava/lang/Object;)Ljava/lang/String;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method

.method public static final largest(Ljava/util/List;)Ljava/lang/Comparable;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<T::",
            "Ljava/lang/Comparable<",
            "-TT;>;>(",
            "Ljava/util/List<",
            "+TT;>;)TT;"
        }
    .end annotation

    .line 1
    invoke-static {p0}, Lfx/kotlin/multifile/Multi__PartBKt;->largest(Ljava/util/List;)Ljava/lang/Comparable;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method

.method public static final pad(Ljava/lang/String;IC)Ljava/lang/String;
    .registers 3

    .line 1
    invoke-static {p0, p1, p2}, Lfx/kotlin/multifile/Multi__PartAKt;->pad(Ljava/lang/String;IC)Ljava/lang/String;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method

.method public static synthetic pad$default(Ljava/lang/String;ICILjava/lang/Object;)Ljava/lang/String;
    .registers 5

    .line 1
    invoke-static {p0, p1, p2, p3, p4}, Lfx/kotlin/multifile/Multi__PartAKt;->pad$default(Ljava/lang/String;ICILjava/lang/Object;)Ljava/lang/String;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method

.method public static final setHits(I)V
    .registers 1

    .line 1
    invoke-static {p0}, Lfx/kotlin/multifile/Multi__PartAKt;->setHits(I)V

    .line 2
    .line 3
    .line 4
    return-void
.end method

.method public static final setLastName(Ljava/lang/String;)V
    .registers 1

    .line 1
    invoke-static {p0}, Lfx/kotlin/multifile/Multi__PartBKt;->setLastName(Ljava/lang/String;)V

    .line 2
    .line 3
    .line 4
    return-void
.end method

.method public static final shout(Ljava/lang/String;)Ljava/lang/String;
    .registers 1

    .line 1
    invoke-static {p0}, Lfx/kotlin/multifile/Multi__PartAKt;->shout(Ljava/lang/String;)Ljava/lang/String;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method

.method public static final suffix()Ljava/lang/String;
    .registers 1

    .line 1
    invoke-static {}, Lfx/kotlin/multifile/Multi__PartBKt;->suffix()Ljava/lang/String;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    return-object v0
.end method

.method public static final timed(Lc;)Le;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<T:",
            "Ljava/lang/Object;",
            ">(",
            "Lc;",
            ")",
            "Le;"
        }
    .end annotation

    .line 1
    invoke-static {p0}, Lfx/kotlin/multifile/Multi__PartAKt;->timed(Lc;)Le;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method

.method public static final wrap(Ljava/lang/String;)Ljava/lang/String;
    .registers 1

    .line 1
    invoke-static {p0}, Lfx/kotlin/multifile/Multi__PartAKt;->wrap(Ljava/lang/String;)Ljava/lang/String;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method
