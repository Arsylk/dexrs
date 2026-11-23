.class public final Lh4;
.super Lx4;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


# static fields
.field public static final c:Lh4;


# direct methods
.method static constructor <clinit>()V
    .registers 4

    .line 1
    new-instance v0, Lh4;

    .line 2
    .line 3
    const/4 v1, 0x2

    .line 4
    const/4 v2, 0x1

    .line 5
    const/4 v3, 0x0

    .line 6
    invoke-direct {v0, v3, v1, v2}, Lx4;-><init>(III)V

    .line 7
    .line 8
    .line 9
    sput-object v0, Lh4;->c:Lh4;

    .line 10
    .line 11
    return-void
.end method


# virtual methods
.method public final a(Ly4;Lb4;Lh6;La1;)V
    .registers 8

    .line 1
    const/4 p0, 0x0

    .line 2
    invoke-virtual {p1, p0}, Ly4;->b(I)Ljava/lang/Object;

    .line 3
    .line 4
    .line 5
    move-result-object p0

    .line 6
    check-cast p0, Le;

    .line 7
    .line 8
    const/4 p2, 0x1

    .line 9
    invoke-virtual {p1, p2}, Ly4;->b(I)Ljava/lang/Object;

    .line 10
    .line 11
    .line 12
    move-result-object p1

    .line 13
    iget p4, p3, Lh6;->n:I

    .line 14
    .line 15
    if-nez p4, :cond_1

    .line 16
    .line 17
    iget p4, p3, Lh6;->i:I

    .line 18
    .line 19
    iget v0, p3, Lh6;->j:I

    .line 20
    .line 21
    invoke-virtual {p3, p0}, Lh6;->c(Le;)I

    .line 22
    .line 23
    .line 24
    move-result p0

    .line 25
    iget-object v1, p3, Lh6;->b:[I

    .line 26
    .line 27
    add-int/lit8 v2, p0, 0x1

    .line 28
    .line 29
    invoke-virtual {p3, v2}, Lh6;->p(I)I

    .line 30
    .line 31
    .line 32
    move-result v2

    .line 33
    invoke-virtual {p3, v1, v2}, Lh6;->f([II)I

    .line 34
    .line 35
    .line 36
    move-result v1

    .line 37
    iput v1, p3, Lh6;->i:I

    .line 38
    .line 39
    iput v1, p3, Lh6;->j:I

    .line 40
    .line 41
    invoke-virtual {p3, p2, p0}, Lh6;->t(II)V

    .line 42
    .line 43
    .line 44
    if-lt p4, v1, :cond_0

    .line 45
    .line 46
    add-int/lit8 p4, p4, 0x1

    .line 47
    .line 48
    add-int/lit8 v0, v0, 0x1

    .line 49
    .line 50
    :cond_0
    iget-object p0, p3, Lh6;->c:[Ljava/lang/Object;

    .line 51
    .line 52
    aput-object p1, p0, v1

    .line 53
    .line 54
    iput p4, p3, Lh6;->i:I

    .line 55
    .line 56
    iput v0, p3, Lh6;->j:I

    .line 57
    .line 58
    return-void

    .line 59
    :cond_1
    const-string p0, "Can only append a slot if not current inserting"

    .line 60
    .line 61
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 62
    .line 63
    .line 64
    const/4 p0, 0x0

    .line 65
    throw p0
.end method

.method public final c(I)Ljava/lang/String;
    .registers 3

    .line 1
    if-nez p1, :cond_0

    .line 2
    .line 3
    const-string p0, "anchor"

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
    const-string p0, "value"

    .line 10
    .line 11
    return-object p0

    .line 12
    :cond_1
    invoke-super {p0, p1}, Lx4;->c(I)Ljava/lang/String;

    .line 13
    .line 14
    .line 15
    move-result-object p0

    .line 16
    return-object p0
.end method
