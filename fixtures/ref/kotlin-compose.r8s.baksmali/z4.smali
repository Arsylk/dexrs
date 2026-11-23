.class public final Lz4;
.super Lm7;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


# instance fields
.field public c:[Lx4;

.field public d:I

.field public e:[I

.field public f:I

.field public g:[Ljava/lang/Object;

.field public h:I

.field public i:I

.field public j:I


# direct methods
.method public constructor <init>()V
    .registers 3

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    const/16 v0, 0x10

    .line 5
    .line 6
    new-array v1, v0, [Lx4;

    .line 7
    .line 8
    iput-object v1, p0, Lz4;->c:[Lx4;

    .line 9
    .line 10
    new-array v1, v0, [I

    .line 11
    .line 12
    iput-object v1, p0, Lz4;->e:[I

    .line 13
    .line 14
    new-array v0, v0, [Ljava/lang/Object;

    .line 15
    .line 16
    iput-object v0, p0, Lz4;->g:[Ljava/lang/Object;

    .line 17
    .line 18
    return-void
.end method

.method public static e(I)I
    .registers 2

    .line 1
    if-nez p0, :cond_0

    .line 2
    .line 3
    const/4 p0, 0x0

    .line 4
    return p0

    .line 5
    :cond_0
    rsub-int/lit8 p0, p0, 0x20

    .line 6
    .line 7
    const/4 v0, -0x1

    .line 8
    ushr-int/2addr v0, p0

    .line 9
    return v0
.end method


# virtual methods
.method public final d()V
    .registers 5

    .line 1
    const/4 v0, 0x0

    .line 2
    iput v0, p0, Lz4;->d:I

    .line 3
    .line 4
    iput v0, p0, Lz4;->f:I

    .line 5
    .line 6
    iget-object v1, p0, Lz4;->g:[Ljava/lang/Object;

    .line 7
    .line 8
    iget v2, p0, Lz4;->h:I

    .line 9
    .line 10
    const/4 v3, 0x0

    .line 11
    invoke-static {v1, v0, v2, v3}, Ljava/util/Arrays;->fill([Ljava/lang/Object;IILjava/lang/Object;)V

    .line 12
    .line 13
    .line 14
    iput v0, p0, Lz4;->h:I

    .line 15
    .line 16
    return-void
.end method

.method public final f(Lb4;Lh6;La1;)V
    .registers 9

    .line 1
    iget v0, p0, Lz4;->d:I

    .line 2
    .line 3
    if-eqz v0, :cond_1

    .line 4
    .line 5
    new-instance v0, Ly4;

    .line 6
    .line 7
    invoke-direct {v0, p0}, Ly4;-><init>(Lz4;)V

    .line 8
    .line 9
    .line 10
    :cond_0
    iget-object v1, v0, Ly4;->d:Lz4;

    .line 11
    .line 12
    iget-object v2, v1, Lz4;->c:[Lx4;

    .line 13
    .line 14
    iget v3, v0, Ly4;->a:I

    .line 15
    .line 16
    aget-object v2, v2, v3

    .line 17
    .line 18
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 19
    .line 20
    .line 21
    invoke-virtual {v2, v0, p1, p2, p3}, Lx4;->a(Ly4;Lb4;Lh6;La1;)V

    .line 22
    .line 23
    .line 24
    iget v2, v0, Ly4;->a:I

    .line 25
    .line 26
    iget v3, v1, Lz4;->d:I

    .line 27
    .line 28
    if-ge v2, v3, :cond_1

    .line 29
    .line 30
    iget-object v3, v1, Lz4;->c:[Lx4;

    .line 31
    .line 32
    aget-object v2, v3, v2

    .line 33
    .line 34
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 35
    .line 36
    .line 37
    iget v3, v0, Ly4;->b:I

    .line 38
    .line 39
    iget v4, v2, Lx4;->a:I

    .line 40
    .line 41
    add-int/2addr v3, v4

    .line 42
    iput v3, v0, Ly4;->b:I

    .line 43
    .line 44
    iget v3, v0, Ly4;->c:I

    .line 45
    .line 46
    iget v2, v2, Lx4;->b:I

    .line 47
    .line 48
    add-int/2addr v3, v2

    .line 49
    iput v3, v0, Ly4;->c:I

    .line 50
    .line 51
    iget v2, v0, Ly4;->a:I

    .line 52
    .line 53
    add-int/lit8 v2, v2, 0x1

    .line 54
    .line 55
    iput v2, v0, Ly4;->a:I

    .line 56
    .line 57
    iget v1, v1, Lz4;->d:I

    .line 58
    .line 59
    if-lt v2, v1, :cond_0

    .line 60
    .line 61
    :cond_1
    invoke-virtual {p0}, Lz4;->d()V

    .line 62
    .line 63
    .line 64
    return-void
.end method

.method public final g()Z
    .registers 1

    .line 1
    iget p0, p0, Lz4;->d:I

    .line 2
    .line 3
    if-nez p0, :cond_0

    .line 4
    .line 5
    const/4 p0, 0x1

    .line 6
    return p0

    .line 7
    :cond_0
    const/4 p0, 0x0

    .line 8
    return p0
.end method

.method public final h()Lx4;
    .registers 2

    .line 1
    iget-object v0, p0, Lz4;->c:[Lx4;

    .line 2
    .line 3
    iget p0, p0, Lz4;->d:I

    .line 4
    .line 5
    add-int/lit8 p0, p0, -0x1

    .line 6
    .line 7
    aget-object p0, v0, p0

    .line 8
    .line 9
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 10
    .line 11
    .line 12
    return-object p0
.end method

.method public final i(Lx4;)V
    .registers 5

    .line 1
    iget v0, p1, Lx4;->a:I

    .line 2
    .line 3
    iget v1, p1, Lx4;->b:I

    .line 4
    .line 5
    if-nez v0, :cond_0

    .line 6
    .line 7
    if-nez v1, :cond_0

    .line 8
    .line 9
    invoke-virtual {p0, p1}, Lz4;->j(Lx4;)V

    .line 10
    .line 11
    .line 12
    return-void

    .line 13
    :cond_0
    new-instance p0, Ljava/lang/StringBuilder;

    .line 14
    .line 15
    const-string v2, "Cannot push "

    .line 16
    .line 17
    invoke-direct {p0, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 18
    .line 19
    .line 20
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 21
    .line 22
    .line 23
    const-string p1, " without arguments because it expects "

    .line 24
    .line 25
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 26
    .line 27
    .line 28
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 29
    .line 30
    .line 31
    const-string p1, " ints and "

    .line 32
    .line 33
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 34
    .line 35
    .line 36
    invoke-virtual {p0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 37
    .line 38
    .line 39
    const-string p1, " objects."

    .line 40
    .line 41
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 42
    .line 43
    .line 44
    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 45
    .line 46
    .line 47
    move-result-object p0

    .line 48
    invoke-static {p0}, Lf;->o(Ljava/lang/String;)V

    .line 49
    .line 50
    .line 51
    const/4 p0, 0x0

    .line 52
    throw p0
.end method

.method public final j(Lx4;)V
    .registers 8

    .line 1
    const/4 v0, 0x0

    .line 2
    iput v0, p0, Lz4;->i:I

    .line 3
    .line 4
    iput v0, p0, Lz4;->j:I

    .line 5
    .line 6
    iget v0, p0, Lz4;->d:I

    .line 7
    .line 8
    iget-object v1, p0, Lz4;->c:[Lx4;

    .line 9
    .line 10
    array-length v2, v1

    .line 11
    const/16 v3, 0x400

    .line 12
    .line 13
    if-ne v0, v2, :cond_1

    .line 14
    .line 15
    if-le v0, v3, :cond_0

    .line 16
    .line 17
    move v2, v3

    .line 18
    goto :goto_0

    .line 19
    :cond_0
    move v2, v0

    .line 20
    :goto_0
    add-int/2addr v0, v2

    .line 21
    invoke-static {v1, v0}, Ljava/util/Arrays;->copyOf([Ljava/lang/Object;I)[Ljava/lang/Object;

    .line 22
    .line 23
    .line 24
    move-result-object v0

    .line 25
    check-cast v0, [Lx4;

    .line 26
    .line 27
    iput-object v0, p0, Lz4;->c:[Lx4;

    .line 28
    .line 29
    :cond_1
    iget v0, p0, Lz4;->f:I

    .line 30
    .line 31
    iget v1, p1, Lx4;->a:I

    .line 32
    .line 33
    iget v2, p1, Lx4;->b:I

    .line 34
    .line 35
    add-int/2addr v0, v1

    .line 36
    iget-object v1, p0, Lz4;->e:[I

    .line 37
    .line 38
    array-length v4, v1

    .line 39
    if-le v0, v4, :cond_4

    .line 40
    .line 41
    if-le v4, v3, :cond_2

    .line 42
    .line 43
    move v5, v3

    .line 44
    goto :goto_1

    .line 45
    :cond_2
    move v5, v4

    .line 46
    :goto_1
    add-int/2addr v4, v5

    .line 47
    if-lt v4, v0, :cond_3

    .line 48
    .line 49
    move v0, v4

    .line 50
    :cond_3
    invoke-static {v1, v0}, Ljava/util/Arrays;->copyOf([II)[I

    .line 51
    .line 52
    .line 53
    move-result-object v0

    .line 54
    iput-object v0, p0, Lz4;->e:[I

    .line 55
    .line 56
    :cond_4
    iget v0, p0, Lz4;->h:I

    .line 57
    .line 58
    add-int/2addr v0, v2

    .line 59
    iget-object v1, p0, Lz4;->g:[Ljava/lang/Object;

    .line 60
    .line 61
    array-length v4, v1

    .line 62
    if-le v0, v4, :cond_7

    .line 63
    .line 64
    if-gt v4, v3, :cond_5

    .line 65
    .line 66
    move v3, v4

    .line 67
    :cond_5
    add-int/2addr v4, v3

    .line 68
    if-lt v4, v0, :cond_6

    .line 69
    .line 70
    move v0, v4

    .line 71
    :cond_6
    invoke-static {v1, v0}, Ljava/util/Arrays;->copyOf([Ljava/lang/Object;I)[Ljava/lang/Object;

    .line 72
    .line 73
    .line 74
    move-result-object v0

    .line 75
    iput-object v0, p0, Lz4;->g:[Ljava/lang/Object;

    .line 76
    .line 77
    :cond_7
    iget-object v0, p0, Lz4;->c:[Lx4;

    .line 78
    .line 79
    iget v1, p0, Lz4;->d:I

    .line 80
    .line 81
    add-int/lit8 v3, v1, 0x1

    .line 82
    .line 83
    iput v3, p0, Lz4;->d:I

    .line 84
    .line 85
    aput-object p1, v0, v1

    .line 86
    .line 87
    iget v0, p0, Lz4;->f:I

    .line 88
    .line 89
    iget p1, p1, Lx4;->a:I

    .line 90
    .line 91
    add-int/2addr v0, p1

    .line 92
    iput v0, p0, Lz4;->f:I

    .line 93
    .line 94
    iget p1, p0, Lz4;->h:I

    .line 95
    .line 96
    add-int/2addr p1, v2

    .line 97
    iput p1, p0, Lz4;->h:I

    .line 98
    .line 99
    return-void
.end method
