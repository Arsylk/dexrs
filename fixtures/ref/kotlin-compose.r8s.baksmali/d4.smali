.class public final Ld4;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"

# interfaces
.implements Lr2;
.implements Lf1;


# static fields
.field public static final b:Ld4;


# instance fields
.field public final a:Ld1;


# direct methods
.method static constructor <clinit>()V
    .registers 2

    .line 1
    new-instance v0, Ld4;

    .line 2
    .line 3
    sget-object v1, Ld1;->d:Ld1;

    .line 4
    .line 5
    invoke-direct {v0, v1}, Ld4;-><init>(Ld1;)V

    .line 6
    .line 7
    .line 8
    sput-object v0, Ld4;->b:Ld4;

    .line 9
    .line 10
    return-void
.end method

.method public constructor <init>(Ld1;)V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Ld4;->a:Ld1;

    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final bridge a(Ld1;)Lf1;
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

.method public final bridge b(Ld1;)Lg1;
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

.method public final f(Ly2;)Lo;
    .registers 2

    .line 1
    sget-object p0, Le4;->a:Le4;

    .line 2
    .line 3
    return-object p0
.end method

.method public final getKey()Ld1;
    .registers 1

    .line 1
    iget-object p0, p0, Ld4;->a:Ld1;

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
