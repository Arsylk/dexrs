.class public final Lt4;
.super Lx4;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# static fields
.field public static final c:Lt4;


# direct methods
.method static constructor <clinit>()V
    .registers 4

    .line 1
    new-instance v0, Lt4;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    const/4 v2, 0x2

    .line 5
    const/4 v3, 0x1

    .line 6
    invoke-direct {v0, v3, v1, v2}, Lx4;-><init>(III)V

    .line 7
    .line 8
    .line 9
    sput-object v0, Lt4;->c:Lt4;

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
    invoke-virtual {p1, p0}, Ly4;->a(I)I

    .line 3
    .line 4
    .line 5
    move-result p1

    .line 6
    iget p2, p3, Lh6;->v:I

    .line 7
    .line 8
    iget-object p4, p3, Lh6;->b:[I

    .line 9
    .line 10
    invoke-virtual {p3, p2}, Lh6;->p(I)I

    .line 11
    .line 12
    .line 13
    move-result v0

    .line 14
    invoke-virtual {p3, p4, v0}, Lh6;->D([II)I

    .line 15
    .line 16
    .line 17
    move-result p4

    .line 18
    iget-object v0, p3, Lh6;->b:[I

    .line 19
    .line 20
    const/4 v1, 0x1

    .line 21
    add-int/2addr p2, v1

    .line 22
    invoke-virtual {p3, p2}, Lh6;->p(I)I

    .line 23
    .line 24
    .line 25
    move-result p2

    .line 26
    invoke-virtual {p3, v0, p2}, Lh6;->f([II)I

    .line 27
    .line 28
    .line 29
    move-result p2

    .line 30
    sub-int v0, p2, p1

    .line 31
    .line 32
    invoke-static {p4, v0}, Ljava/lang/Math;->max(II)I

    .line 33
    .line 34
    .line 35
    move-result p4

    .line 36
    :goto_0
    if-ge p4, p2, :cond_1

    .line 37
    .line 38
    iget-object v0, p3, Lh6;->c:[Ljava/lang/Object;

    .line 39
    .line 40
    invoke-virtual {p3, p4}, Lh6;->g(I)I

    .line 41
    .line 42
    .line 43
    move-result v2

    .line 44
    aget-object v0, v0, v2

    .line 45
    .line 46
    instance-of v2, v0, Lo5;

    .line 47
    .line 48
    if-eqz v2, :cond_0

    .line 49
    .line 50
    check-cast v0, Lo5;

    .line 51
    .line 52
    invoke-virtual {v0}, Lo5;->c()V

    .line 53
    .line 54
    .line 55
    :cond_0
    add-int/lit8 p4, p4, 0x1

    .line 56
    .line 57
    goto :goto_0

    .line 58
    :cond_1
    if-lez p1, :cond_2

    .line 59
    .line 60
    move p2, v1

    .line 61
    goto :goto_1

    .line 62
    :cond_2
    move p2, p0

    .line 63
    :goto_1
    invoke-static {p2}, Lm2;->k(Z)V

    .line 64
    .line 65
    .line 66
    iget p2, p3, Lh6;->v:I

    .line 67
    .line 68
    iget-object p4, p3, Lh6;->b:[I

    .line 69
    .line 70
    invoke-virtual {p3, p2}, Lh6;->p(I)I

    .line 71
    .line 72
    .line 73
    move-result v0

    .line 74
    invoke-virtual {p3, p4, v0}, Lh6;->D([II)I

    .line 75
    .line 76
    .line 77
    move-result p4

    .line 78
    iget-object v0, p3, Lh6;->b:[I

    .line 79
    .line 80
    add-int/lit8 v2, p2, 0x1

    .line 81
    .line 82
    invoke-virtual {p3, v2}, Lh6;->p(I)I

    .line 83
    .line 84
    .line 85
    move-result v2

    .line 86
    invoke-virtual {p3, v0, v2}, Lh6;->f([II)I

    .line 87
    .line 88
    .line 89
    move-result v0

    .line 90
    sub-int/2addr v0, p1

    .line 91
    if-lt v0, p4, :cond_3

    .line 92
    .line 93
    move p0, v1

    .line 94
    :cond_3
    invoke-static {p0}, Lm2;->k(Z)V

    .line 95
    .line 96
    .line 97
    invoke-virtual {p3, v0, p1, p2}, Lh6;->B(III)V

    .line 98
    .line 99
    .line 100
    iget p0, p3, Lh6;->i:I

    .line 101
    .line 102
    if-lt p0, p4, :cond_4

    .line 103
    .line 104
    sub-int/2addr p0, p1

    .line 105
    iput p0, p3, Lh6;->i:I

    .line 106
    .line 107
    :cond_4
    return-void
.end method

.method public final b(I)Ljava/lang/String;
    .registers 2

    .line 1
    if-nez p1, :cond_0

    .line 2
    .line 3
    const-string p0, "count"

    .line 4
    .line 5
    return-object p0

    .line 6
    :cond_0
    invoke-super {p0, p1}, Lx4;->b(I)Ljava/lang/String;

    .line 7
    .line 8
    .line 9
    move-result-object p0

    .line 10
    return-object p0
.end method
