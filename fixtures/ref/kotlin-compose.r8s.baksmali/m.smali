.class public final Lm;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"

# interfaces
.implements Lf1;


# instance fields
.field public final a:Lk;


# direct methods
.method public constructor <init>()V
    .registers 3

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    new-instance v0, Ljava/util/ArrayList;

    .line 5
    .line 6
    new-instance v0, Ljava/util/ArrayList;

    .line 7
    .line 8
    new-instance v0, Lk;

    .line 9
    .line 10
    const/4 v1, 0x0

    .line 11
    invoke-direct {v0, v1}, Ljava/util/concurrent/atomic/AtomicInteger;-><init>(I)V

    .line 12
    .line 13
    .line 14
    iput-object v0, p0, Lm;->a:Lk;

    .line 15
    .line 16
    return-void
.end method


# virtual methods
.method public final a(Ld1;)Lf1;
    .registers 2

    .line 1
    invoke-static {p0, p1}, Lk7;->c(Lf1;Ld1;)Lf1;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method

.method public final b(Ld1;)Lg1;
    .registers 2

    .line 1
    invoke-static {p0, p1}, Lk7;->d(Lf1;Ld1;)Lg1;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method

.method public final e(Ljava/lang/Object;Lu1;)Ljava/lang/Object;
    .registers 3

    .line 1
    invoke-interface {p2, p1, p0}, Lu1;->f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method

.method public final getKey()Ld1;
    .registers 1

    .line 1
    sget-object p0, Ld1;->e:Ld1;

    .line 2
    .line 3
    return-object p0
.end method
