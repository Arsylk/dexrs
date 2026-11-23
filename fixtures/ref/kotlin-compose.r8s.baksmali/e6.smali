.class public final Le6;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


# instance fields
.field public final a:Lf6;

.field public final b:[I

.field public final c:I

.field public final d:[Ljava/lang/Object;

.field public final e:I

.field public f:Z

.field public g:I

.field public h:I

.field public i:I

.field public final j:Ll2;

.field public k:I

.field public l:I

.field public m:I

.field public n:Z


# direct methods
.method public constructor <init>(Lf6;)V
    .registers 4

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Le6;->a:Lf6;

    .line 5
    .line 6
    iget-object v0, p1, Lf6;->a:[I

    .line 7
    .line 8
    iput-object v0, p0, Le6;->b:[I

    .line 9
    .line 10
    iget v0, p1, Lf6;->b:I

    .line 11
    .line 12
    iput v0, p0, Le6;->c:I

    .line 13
    .line 14
    iget-object v1, p1, Lf6;->c:[Ljava/lang/Object;

    .line 15
    .line 16
    iput-object v1, p0, Le6;->d:[Ljava/lang/Object;

    .line 17
    .line 18
    iget p1, p1, Lf6;->d:I

    .line 19
    .line 20
    iput p1, p0, Le6;->e:I

    .line 21
    .line 22
    iput v0, p0, Le6;->h:I

    .line 23
    .line 24
    const/4 p1, -0x1

    .line 25
    iput p1, p0, Le6;->i:I

    .line 26
    .line 27
    new-instance p1, Ll2;

    .line 28
    .line 29
    invoke-direct {p1}, Ll2;-><init>()V

    .line 30
    .line 31
    .line 32
    iput-object p1, p0, Le6;->j:Ll2;

    .line 33
    .line 34
    return-void
.end method


# virtual methods
.method public final a(I)Le;
    .registers 4

    .line 1
    iget-object v0, p0, Le6;->a:Lf6;

    .line 2
    .line 3
    iget-object v0, v0, Lf6;->h:Ljava/util/ArrayList;

    .line 4
    .line 5
    iget p0, p0, Le6;->c:I

    .line 6
    .line 7
    invoke-static {v0, p1, p0}, Lf;->m(Ljava/util/ArrayList;II)I

    .line 8
    .line 9
    .line 10
    move-result p0

    .line 11
    if-gez p0, :cond_0

    .line 12
    .line 13
    new-instance v1, Le;

    .line 14
    .line 15
    invoke-direct {v1, p1}, Le;-><init>(I)V

    .line 16
    .line 17
    .line 18
    add-int/lit8 p0, p0, 0x1

    .line 19
    .line 20
    neg-int p0, p0

    .line 21
    invoke-virtual {v0, p0, v1}, Ljava/util/ArrayList;->add(ILjava/lang/Object;)V

    .line 22
    .line 23
    .line 24
    return-object v1

    .line 25
    :cond_0
    invoke-virtual {v0, p0}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 26
    .line 27
    .line 28
    move-result-object p0

    .line 29
    check-cast p0, Le;

    .line 30
    .line 31
    return-object p0
.end method

.method public final b([II)Ljava/lang/Object;
    .registers 5

    .line 1
    invoke-static {p1, p2}, Lf;->f([II)Z

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    if-eqz v0, :cond_1

    .line 6
    .line 7
    mul-int/lit8 p2, p2, 0x5

    .line 8
    .line 9
    array-length v0, p1

    .line 10
    if-lt p2, v0, :cond_0

    .line 11
    .line 12
    array-length p1, p1

    .line 13
    goto :goto_1

    .line 14
    :cond_0
    add-int/lit8 v0, p2, 0x4

    .line 15
    .line 16
    aget v0, p1, v0

    .line 17
    .line 18
    const/4 v1, 0x1

    .line 19
    add-int/2addr p2, v1

    .line 20
    aget p1, p1, p2

    .line 21
    .line 22
    shr-int/lit8 p1, p1, 0x1d

    .line 23
    .line 24
    const/4 p2, 0x2

    .line 25
    packed-switch p1, :pswitch_data_0

    .line 26
    .line 27
    .line 28
    const/4 v1, 0x3

    .line 29
    goto :goto_0

    .line 30
    :pswitch_0
    move v1, p2

    .line 31
    goto :goto_0

    .line 32
    :pswitch_1
    const/4 v1, 0x0

    .line 33
    :goto_0
    :pswitch_2
    add-int p1, v1, v0

    .line 34
    .line 35
    :goto_1
    iget-object p0, p0, Le6;->d:[Ljava/lang/Object;

    .line 36
    .line 37
    aget-object p0, p0, p1

    .line 38
    .line 39
    return-object p0

    .line 40
    :cond_1
    sget-object p0, Lt0;->a:Ld1;

    .line 41
    .line 42
    return-object p0

    .line 43
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_2
        :pswitch_2
        :pswitch_0
        :pswitch_2
        :pswitch_0
        :pswitch_0
    .end packed-switch
.end method

.method public final c()V
    .registers 2

    .line 1
    const/4 v0, 0x1

    .line 2
    iput-boolean v0, p0, Le6;->f:Z

    .line 3
    .line 4
    iget-object p0, p0, Le6;->a:Lf6;

    .line 5
    .line 6
    iget v0, p0, Lf6;->e:I

    .line 7
    .line 8
    if-lez v0, :cond_0

    .line 9
    .line 10
    add-int/lit8 v0, v0, -0x1

    .line 11
    .line 12
    iput v0, p0, Lf6;->e:I

    .line 13
    .line 14
    return-void

    .line 15
    :cond_0
    const-string p0, "Unexpected reader close()"

    .line 16
    .line 17
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 18
    .line 19
    .line 20
    const/4 p0, 0x0

    .line 21
    throw p0
.end method

.method public final d()I
    .registers 3

    .line 1
    iget v0, p0, Le6;->g:I

    .line 2
    .line 3
    iget v1, p0, Le6;->h:I

    .line 4
    .line 5
    if-ge v0, v1, :cond_0

    .line 6
    .line 7
    mul-int/lit8 v0, v0, 0x5

    .line 8
    .line 9
    iget-object p0, p0, Le6;->b:[I

    .line 10
    .line 11
    aget p0, p0, v0

    .line 12
    .line 13
    return p0

    .line 14
    :cond_0
    const/4 p0, 0x0

    .line 15
    return p0
.end method

.method public final e()Ljava/lang/Object;
    .registers 3

    .line 1
    iget v0, p0, Le6;->k:I

    .line 2
    .line 3
    if-gtz v0, :cond_0

    .line 4
    .line 5
    iget v0, p0, Le6;->l:I

    .line 6
    .line 7
    iget v1, p0, Le6;->m:I

    .line 8
    .line 9
    if-ge v0, v1, :cond_0

    .line 10
    .line 11
    const/4 v1, 0x1

    .line 12
    iput-boolean v1, p0, Le6;->n:Z

    .line 13
    .line 14
    add-int/lit8 v1, v0, 0x1

    .line 15
    .line 16
    iput v1, p0, Le6;->l:I

    .line 17
    .line 18
    iget-object p0, p0, Le6;->d:[Ljava/lang/Object;

    .line 19
    .line 20
    aget-object p0, p0, v0

    .line 21
    .line 22
    return-object p0

    .line 23
    :cond_0
    const/4 v0, 0x0

    .line 24
    iput-boolean v0, p0, Le6;->n:Z

    .line 25
    .line 26
    sget-object p0, Lt0;->a:Ld1;

    .line 27
    .line 28
    return-object p0
.end method

.method public final f(I)Ljava/lang/Object;
    .registers 4

    .line 1
    iget-object v0, p0, Le6;->b:[I

    .line 2
    .line 3
    invoke-static {v0, p1}, Lf;->i([II)Z

    .line 4
    .line 5
    .line 6
    move-result v1

    .line 7
    if-eqz v1, :cond_1

    .line 8
    .line 9
    invoke-static {v0, p1}, Lf;->i([II)Z

    .line 10
    .line 11
    .line 12
    move-result v1

    .line 13
    if-eqz v1, :cond_0

    .line 14
    .line 15
    mul-int/lit8 p1, p1, 0x5

    .line 16
    .line 17
    add-int/lit8 p1, p1, 0x4

    .line 18
    .line 19
    aget p1, v0, p1

    .line 20
    .line 21
    iget-object p0, p0, Le6;->d:[Ljava/lang/Object;

    .line 22
    .line 23
    aget-object p0, p0, p1

    .line 24
    .line 25
    return-object p0

    .line 26
    :cond_0
    sget-object p0, Lt0;->a:Ld1;

    .line 27
    .line 28
    return-object p0

    .line 29
    :cond_1
    const/4 p0, 0x0

    .line 30
    return-object p0
.end method

.method public final g([II)Ljava/lang/Object;
    .registers 5

    .line 1
    invoke-static {p1, p2}, Lf;->g([II)Z

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    if-eqz v0, :cond_0

    .line 6
    .line 7
    mul-int/lit8 p2, p2, 0x5

    .line 8
    .line 9
    add-int/lit8 v0, p2, 0x4

    .line 10
    .line 11
    aget v0, p1, v0

    .line 12
    .line 13
    const/4 v1, 0x1

    .line 14
    add-int/2addr p2, v1

    .line 15
    aget p1, p1, p2

    .line 16
    .line 17
    shr-int/lit8 p1, p1, 0x1e

    .line 18
    .line 19
    const/4 p2, 0x2

    .line 20
    packed-switch p1, :pswitch_data_0

    .line 21
    .line 22
    .line 23
    const/4 v1, 0x3

    .line 24
    goto :goto_0

    .line 25
    :pswitch_0
    move v1, p2

    .line 26
    goto :goto_0

    .line 27
    :pswitch_1
    const/4 v1, 0x0

    .line 28
    :goto_0
    :pswitch_2
    add-int/2addr v1, v0

    .line 29
    iget-object p0, p0, Le6;->d:[Ljava/lang/Object;

    .line 30
    .line 31
    aget-object p0, p0, v1

    .line 32
    .line 33
    return-object p0

    .line 34
    :cond_0
    const/4 p0, 0x0

    .line 35
    return-object p0

    .line 36
    nop

    .line 37
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_2
        :pswitch_2
        :pswitch_0
        :pswitch_2
        :pswitch_0
        :pswitch_0
    .end packed-switch
.end method

.method public final h(I)V
    .registers 4

    .line 1
    iget v0, p0, Le6;->k:I

    .line 2
    .line 3
    if-nez v0, :cond_2

    .line 4
    .line 5
    iput p1, p0, Le6;->g:I

    .line 6
    .line 7
    iget-object v0, p0, Le6;->b:[I

    .line 8
    .line 9
    iget v1, p0, Le6;->c:I

    .line 10
    .line 11
    if-ge p1, v1, :cond_0

    .line 12
    .line 13
    mul-int/lit8 p1, p1, 0x5

    .line 14
    .line 15
    add-int/lit8 p1, p1, 0x2

    .line 16
    .line 17
    aget p1, v0, p1

    .line 18
    .line 19
    goto :goto_0

    .line 20
    :cond_0
    const/4 p1, -0x1

    .line 21
    :goto_0
    iput p1, p0, Le6;->i:I

    .line 22
    .line 23
    if-gez p1, :cond_1

    .line 24
    .line 25
    iput v1, p0, Le6;->h:I

    .line 26
    .line 27
    goto :goto_1

    .line 28
    :cond_1
    mul-int/lit8 v1, p1, 0x5

    .line 29
    .line 30
    add-int/lit8 v1, v1, 0x3

    .line 31
    .line 32
    aget v0, v0, v1

    .line 33
    .line 34
    add-int/2addr v0, p1

    .line 35
    iput v0, p0, Le6;->h:I

    .line 36
    .line 37
    :goto_1
    const/4 p1, 0x0

    .line 38
    iput p1, p0, Le6;->l:I

    .line 39
    .line 40
    iput p1, p0, Le6;->m:I

    .line 41
    .line 42
    return-void

    .line 43
    :cond_2
    const-string p0, "Cannot reposition while in an empty region"

    .line 44
    .line 45
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 46
    .line 47
    .line 48
    const/4 p0, 0x0

    .line 49
    throw p0
.end method

.method public final i()I
    .registers 5

    .line 1
    iget v0, p0, Le6;->k:I

    .line 2
    .line 3
    if-nez v0, :cond_1

    .line 4
    .line 5
    iget v0, p0, Le6;->g:I

    .line 6
    .line 7
    iget-object v1, p0, Le6;->b:[I

    .line 8
    .line 9
    invoke-static {v1, v0}, Lf;->i([II)Z

    .line 10
    .line 11
    .line 12
    move-result v0

    .line 13
    if-eqz v0, :cond_0

    .line 14
    .line 15
    const/4 v0, 0x1

    .line 16
    goto :goto_0

    .line 17
    :cond_0
    iget v0, p0, Le6;->g:I

    .line 18
    .line 19
    invoke-static {v1, v0}, Lf;->k([II)I

    .line 20
    .line 21
    .line 22
    move-result v0

    .line 23
    :goto_0
    iget v2, p0, Le6;->g:I

    .line 24
    .line 25
    mul-int/lit8 v3, v2, 0x5

    .line 26
    .line 27
    add-int/lit8 v3, v3, 0x3

    .line 28
    .line 29
    aget v1, v1, v3

    .line 30
    .line 31
    add-int/2addr v1, v2

    .line 32
    iput v1, p0, Le6;->g:I

    .line 33
    .line 34
    return v0

    .line 35
    :cond_1
    const-string p0, "Cannot skip while in an empty region"

    .line 36
    .line 37
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 38
    .line 39
    .line 40
    const/4 p0, 0x0

    .line 41
    throw p0
.end method

.method public final j()V
    .registers 3

    .line 1
    iget v0, p0, Le6;->k:I

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    if-nez v0, :cond_0

    .line 5
    .line 6
    const/4 v0, 0x1

    .line 7
    goto :goto_0

    .line 8
    :cond_0
    move v0, v1

    .line 9
    :goto_0
    if-eqz v0, :cond_1

    .line 10
    .line 11
    iget v0, p0, Le6;->h:I

    .line 12
    .line 13
    iput v0, p0, Le6;->g:I

    .line 14
    .line 15
    iput v1, p0, Le6;->l:I

    .line 16
    .line 17
    iput v1, p0, Le6;->m:I

    .line 18
    .line 19
    return-void

    .line 20
    :cond_1
    const-string p0, "Cannot skip the enclosing group while in an empty region"

    .line 21
    .line 22
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 23
    .line 24
    .line 25
    const/4 p0, 0x0

    .line 26
    throw p0
.end method

.method public final k()V
    .registers 7

    .line 1
    iget v0, p0, Le6;->k:I

    .line 2
    .line 3
    if-gtz v0, :cond_3

    .line 4
    .line 5
    iget v0, p0, Le6;->i:I

    .line 6
    .line 7
    iget v1, p0, Le6;->g:I

    .line 8
    .line 9
    mul-int/lit8 v2, v1, 0x5

    .line 10
    .line 11
    add-int/lit8 v3, v2, 0x2

    .line 12
    .line 13
    iget-object v4, p0, Le6;->b:[I

    .line 14
    .line 15
    aget v3, v4, v3

    .line 16
    .line 17
    if-ne v3, v0, :cond_2

    .line 18
    .line 19
    iget v0, p0, Le6;->l:I

    .line 20
    .line 21
    iget v3, p0, Le6;->m:I

    .line 22
    .line 23
    iget-object v5, p0, Le6;->j:Ll2;

    .line 24
    .line 25
    if-nez v0, :cond_0

    .line 26
    .line 27
    if-nez v3, :cond_0

    .line 28
    .line 29
    const/4 v0, -0x1

    .line 30
    invoke-virtual {v5, v0}, Ll2;->c(I)V

    .line 31
    .line 32
    .line 33
    goto :goto_0

    .line 34
    :cond_0
    invoke-virtual {v5, v0}, Ll2;->c(I)V

    .line 35
    .line 36
    .line 37
    :goto_0
    iput v1, p0, Le6;->i:I

    .line 38
    .line 39
    add-int/lit8 v2, v2, 0x3

    .line 40
    .line 41
    aget v0, v4, v2

    .line 42
    .line 43
    add-int/2addr v0, v1

    .line 44
    iput v0, p0, Le6;->h:I

    .line 45
    .line 46
    add-int/lit8 v0, v1, 0x1

    .line 47
    .line 48
    iput v0, p0, Le6;->g:I

    .line 49
    .line 50
    invoke-static {v4, v1}, Lf;->n([II)I

    .line 51
    .line 52
    .line 53
    move-result v2

    .line 54
    iput v2, p0, Le6;->l:I

    .line 55
    .line 56
    iget v2, p0, Le6;->c:I

    .line 57
    .line 58
    add-int/lit8 v2, v2, -0x1

    .line 59
    .line 60
    if-lt v1, v2, :cond_1

    .line 61
    .line 62
    iget v0, p0, Le6;->e:I

    .line 63
    .line 64
    goto :goto_1

    .line 65
    :cond_1
    mul-int/lit8 v0, v0, 0x5

    .line 66
    .line 67
    add-int/lit8 v0, v0, 0x4

    .line 68
    .line 69
    aget v0, v4, v0

    .line 70
    .line 71
    :goto_1
    iput v0, p0, Le6;->m:I

    .line 72
    .line 73
    return-void

    .line 74
    :cond_2
    const-string p0, "Invalid slot table detected"

    .line 75
    .line 76
    invoke-static {p0}, Lf;->o(Ljava/lang/String;)V

    .line 77
    .line 78
    .line 79
    const/4 p0, 0x0

    .line 80
    throw p0

    .line 81
    :cond_3
    return-void
.end method

.method public final toString()Ljava/lang/String;
    .registers 3

    .line 1
    new-instance v0, Ljava/lang/StringBuilder;

    .line 2
    .line 3
    const-string v1, "SlotReader(current="

    .line 4
    .line 5
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 6
    .line 7
    .line 8
    iget v1, p0, Le6;->g:I

    .line 9
    .line 10
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 11
    .line 12
    .line 13
    const-string v1, ", key="

    .line 14
    .line 15
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 16
    .line 17
    .line 18
    invoke-virtual {p0}, Le6;->d()I

    .line 19
    .line 20
    .line 21
    move-result v1

    .line 22
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 23
    .line 24
    .line 25
    const-string v1, ", parent="

    .line 26
    .line 27
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 28
    .line 29
    .line 30
    iget v1, p0, Le6;->i:I

    .line 31
    .line 32
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 33
    .line 34
    .line 35
    const-string v1, ", end="

    .line 36
    .line 37
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 38
    .line 39
    .line 40
    iget p0, p0, Le6;->h:I

    .line 41
    .line 42
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 43
    .line 44
    .line 45
    const/16 p0, 0x29

    .line 46
    .line 47
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 48
    .line 49
    .line 50
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 51
    .line 52
    .line 53
    move-result-object p0

    .line 54
    return-object p0
.end method
