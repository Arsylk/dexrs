.class public final Lq4;
.super Lx4;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


# static fields
.field public static final c:Lq4;


# direct methods
.method static constructor <clinit>()V
    .registers 4

    .line 1
    new-instance v0, Lq4;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    const/4 v2, 0x2

    .line 5
    const/4 v3, 0x3

    .line 6
    invoke-direct {v0, v3, v1, v2}, Lx4;-><init>(III)V

    .line 7
    .line 8
    .line 9
    sput-object v0, Lq4;->c:Lq4;

    .line 10
    .line 11
    return-void
.end method


# virtual methods
.method public final a(Ly4;Lb4;Lh6;La1;)V
    .registers 5

    .line 1
    const/4 p0, 0x0

    .line 2
    invoke-virtual {p1, p0}, Ly4;->a(I)I

    .line 3
    .line 4
    .line 5
    const/4 p0, 0x1

    .line 6
    invoke-virtual {p1, p0}, Ly4;->a(I)I

    .line 7
    .line 8
    .line 9
    const/4 p0, 0x2

    .line 10
    invoke-virtual {p1, p0}, Ly4;->a(I)I

    .line 11
    .line 12
    .line 13
    return-void
.end method

.method public final b(I)Ljava/lang/String;
    .registers 3

    .line 1
    if-nez p1, :cond_0

    .line 2
    .line 3
    const-string p0, "from"

    .line 4
    .line 5
    return-object p0

    .line 6
    :cond_0
    const/4 v0, 0x1

    .line 7
    if-ne p1, v0, :cond_1

    .line 8
    .line 9
    const-string p0, "to"

    .line 10
    .line 11
    return-object p0

    .line 12
    :cond_1
    const/4 v0, 0x2

    .line 13
    if-ne p1, v0, :cond_2

    .line 14
    .line 15
    const-string p0, "count"

    .line 16
    .line 17
    return-object p0

    .line 18
    :cond_2
    invoke-super {p0, p1}, Lx4;->b(I)Ljava/lang/String;

    .line 19
    .line 20
    .line 21
    move-result-object p0

    .line 22
    return-object p0
.end method
