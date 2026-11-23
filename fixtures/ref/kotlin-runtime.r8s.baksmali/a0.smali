.class public final La0;
.super La;
.source "r8-map-id-8c074b789b7d2bfb16a7197b0d1113ef9fd18f3f9cbf097ae645cffd76a73e8a"

# interfaces
.implements Ljava/util/RandomAccess;
.implements Ljava/io/Serializable;


# instance fields
.field public a:[Ljava/lang/Object;

.field public final b:I

.field public c:I

.field public final d:La0;

.field public final e:Lb0;


# direct methods
.method public constructor <init>([Ljava/lang/Object;IILa0;Lb0;)V
    .registers 6

    .line 1
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    invoke-virtual {p5}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 5
    .line 6
    .line 7
    invoke-direct {p0}, Ljava/util/AbstractList;-><init>()V

    .line 8
    .line 9
    .line 10
    iput-object p1, p0, La0;->a:[Ljava/lang/Object;

    .line 11
    .line 12
    iput p2, p0, La0;->b:I

    .line 13
    .line 14
    iput p3, p0, La0;->c:I

    .line 15
    .line 16
    iput-object p4, p0, La0;->d:La0;

    .line 17
    .line 18
    iput-object p5, p0, La0;->e:Lb0;

    .line 19
    .line 20
    invoke-static {p5}, Lb0;->c(Lb0;)I

    .line 21
    .line 22
    .line 23
    move-result p1

    .line 24
    iput p1, p0, Ljava/util/AbstractList;->modCount:I

    .line 25
    .line 26
    return-void
.end method

.method public static final synthetic c(La0;)I
    .registers 1

    .line 1
    iget p0, p0, Ljava/util/AbstractList;->modCount:I

    .line 2
    .line 3
    return p0
.end method


# virtual methods
.method public final a()I
    .registers 1

    .line 1
    invoke-virtual {p0}, La0;->f()V

    .line 2
    .line 3
    .line 4
    iget p0, p0, La0;->c:I

    .line 5
    .line 6
    return p0
.end method

.method public final add(ILjava/lang/Object;)V
    .registers 4

    .line 1
    invoke-virtual {p0}, La0;->g()V

    .line 2
    .line 3
    .line 4
    invoke-virtual {p0}, La0;->f()V

    .line 5
    .line 6
    .line 7
    iget v0, p0, La0;->c:I

    .line 8
    .line 9
    if-ltz p1, :cond_0

    .line 10
    .line 11
    if-gt p1, v0, :cond_0

    .line 12
    .line 13
    iget v0, p0, La0;->b:I

    .line 14
    .line 15
    add-int/2addr v0, p1

    .line 16
    invoke-virtual {p0, v0, p2}, La0;->e(ILjava/lang/Object;)V

    .line 17
    .line 18
    .line 19
    return-void

    .line 20
    :cond_0
    const-string p0, "index: "

    .line 21
    .line 22
    const-string p2, ", size: "

    .line 23
    .line 24
    invoke-static {p0, p1, p2, v0}, Ln;->a(Ljava/lang/String;ILjava/lang/Object;I)V

    .line 25
    .line 26
    .line 27
    return-void
.end method

.method public final add(Ljava/lang/Object;)Z
    .registers 4

    .line 28
    invoke-virtual {p0}, La0;->g()V

    .line 29
    invoke-virtual {p0}, La0;->f()V

    .line 30
    iget v0, p0, La0;->b:I

    iget v1, p0, La0;->c:I

    add-int/2addr v0, v1

    invoke-virtual {p0, v0, p1}, La0;->e(ILjava/lang/Object;)V

    const/4 p0, 0x1

    return p0
.end method

.method public final addAll(ILjava/util/Collection;)Z
    .registers 6

    .line 1
    invoke-virtual {p2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    invoke-virtual {p0}, La0;->g()V

    .line 5
    .line 6
    .line 7
    invoke-virtual {p0}, La0;->f()V

    .line 8
    .line 9
    .line 10
    iget v0, p0, La0;->c:I

    .line 11
    .line 12
    const/4 v1, 0x0

    .line 13
    if-ltz p1, :cond_1

    .line 14
    .line 15
    if-gt p1, v0, :cond_1

    .line 16
    .line 17
    invoke-interface {p2}, Ljava/util/Collection;->size()I

    .line 18
    .line 19
    .line 20
    move-result v0

    .line 21
    iget v2, p0, La0;->b:I

    .line 22
    .line 23
    add-int/2addr v2, p1

    .line 24
    invoke-virtual {p0, v2, p2, v0}, La0;->d(ILjava/util/Collection;I)V

    .line 25
    .line 26
    .line 27
    if-lez v0, :cond_0

    .line 28
    .line 29
    const/4 p0, 0x1

    .line 30
    return p0

    .line 31
    :cond_0
    return v1

    .line 32
    :cond_1
    const-string p0, "index: "

    .line 33
    .line 34
    const-string p2, ", size: "

    .line 35
    .line 36
    invoke-static {p0, p1, p2, v0}, Ln;->a(Ljava/lang/String;ILjava/lang/Object;I)V

    .line 37
    .line 38
    .line 39
    return v1
.end method

.method public final addAll(Ljava/util/Collection;)Z
    .registers 5

    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 40
    invoke-virtual {p0}, La0;->g()V

    .line 41
    invoke-virtual {p0}, La0;->f()V

    .line 42
    invoke-interface {p1}, Ljava/util/Collection;->size()I

    move-result v0

    .line 43
    iget v1, p0, La0;->b:I

    iget v2, p0, La0;->c:I

    add-int/2addr v1, v2

    invoke-virtual {p0, v1, p1, v0}, La0;->d(ILjava/util/Collection;I)V

    if-lez v0, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method public final b(I)Ljava/lang/Object;
    .registers 4

    .line 1
    invoke-virtual {p0}, La0;->g()V

    .line 2
    .line 3
    .line 4
    invoke-virtual {p0}, La0;->f()V

    .line 5
    .line 6
    .line 7
    iget v0, p0, La0;->c:I

    .line 8
    .line 9
    if-ltz p1, :cond_0

    .line 10
    .line 11
    if-ge p1, v0, :cond_0

    .line 12
    .line 13
    iget v0, p0, La0;->b:I

    .line 14
    .line 15
    add-int/2addr v0, p1

    .line 16
    invoke-virtual {p0, v0}, La0;->h(I)Ljava/lang/Object;

    .line 17
    .line 18
    .line 19
    move-result-object p0

    .line 20
    return-object p0

    .line 21
    :cond_0
    const-string p0, "index: "

    .line 22
    .line 23
    const-string v1, ", size: "

    .line 24
    .line 25
    invoke-static {p0, p1, v1, v0}, Ln;->a(Ljava/lang/String;ILjava/lang/Object;I)V

    .line 26
    .line 27
    .line 28
    const/4 p0, 0x0

    .line 29
    return-object p0
.end method

.method public final clear()V
    .registers 3

    .line 1
    invoke-virtual {p0}, La0;->g()V

    .line 2
    .line 3
    .line 4
    invoke-virtual {p0}, La0;->f()V

    .line 5
    .line 6
    .line 7
    iget v0, p0, La0;->b:I

    .line 8
    .line 9
    iget v1, p0, La0;->c:I

    .line 10
    .line 11
    invoke-virtual {p0, v0, v1}, La0;->i(II)V

    .line 12
    .line 13
    .line 14
    return-void
.end method

.method public final d(ILjava/util/Collection;I)V
    .registers 6

    .line 1
    iget v0, p0, Ljava/util/AbstractList;->modCount:I

    .line 2
    .line 3
    add-int/lit8 v0, v0, 0x1

    .line 4
    .line 5
    iput v0, p0, Ljava/util/AbstractList;->modCount:I

    .line 6
    .line 7
    iget-object v0, p0, La0;->e:Lb0;

    .line 8
    .line 9
    iget-object v1, p0, La0;->d:La0;

    .line 10
    .line 11
    if-eqz v1, :cond_0

    .line 12
    .line 13
    invoke-virtual {v1, p1, p2, p3}, La0;->d(ILjava/util/Collection;I)V

    .line 14
    .line 15
    .line 16
    goto :goto_0

    .line 17
    :cond_0
    sget-object v1, Lb0;->d:Lb0;

    .line 18
    .line 19
    invoke-virtual {v0, p1, p2, p3}, Lb0;->d(ILjava/util/Collection;I)V

    .line 20
    .line 21
    .line 22
    :goto_0
    iget-object p1, v0, Lb0;->a:[Ljava/lang/Object;

    .line 23
    .line 24
    iput-object p1, p0, La0;->a:[Ljava/lang/Object;

    .line 25
    .line 26
    iget p1, p0, La0;->c:I

    .line 27
    .line 28
    add-int/2addr p1, p3

    .line 29
    iput p1, p0, La0;->c:I

    .line 30
    .line 31
    return-void
.end method

.method public final e(ILjava/lang/Object;)V
    .registers 5

    .line 1
    iget v0, p0, Ljava/util/AbstractList;->modCount:I

    .line 2
    .line 3
    add-int/lit8 v0, v0, 0x1

    .line 4
    .line 5
    iput v0, p0, Ljava/util/AbstractList;->modCount:I

    .line 6
    .line 7
    iget-object v0, p0, La0;->e:Lb0;

    .line 8
    .line 9
    iget-object v1, p0, La0;->d:La0;

    .line 10
    .line 11
    if-eqz v1, :cond_0

    .line 12
    .line 13
    invoke-virtual {v1, p1, p2}, La0;->e(ILjava/lang/Object;)V

    .line 14
    .line 15
    .line 16
    goto :goto_0

    .line 17
    :cond_0
    sget-object v1, Lb0;->d:Lb0;

    .line 18
    .line 19
    invoke-virtual {v0, p1, p2}, Lb0;->e(ILjava/lang/Object;)V

    .line 20
    .line 21
    .line 22
    :goto_0
    iget-object p1, v0, Lb0;->a:[Ljava/lang/Object;

    .line 23
    .line 24
    iput-object p1, p0, La0;->a:[Ljava/lang/Object;

    .line 25
    .line 26
    iget p1, p0, La0;->c:I

    .line 27
    .line 28
    add-int/lit8 p1, p1, 0x1

    .line 29
    .line 30
    iput p1, p0, La0;->c:I

    .line 31
    .line 32
    return-void
.end method

.method public final equals(Ljava/lang/Object;)Z
    .registers 8

    .line 1
    invoke-virtual {p0}, La0;->f()V

    .line 2
    .line 3
    .line 4
    if-eq p1, p0, :cond_1

    .line 5
    .line 6
    instance-of v0, p1, Ljava/util/List;

    .line 7
    .line 8
    const/4 v1, 0x0

    .line 9
    if-eqz v0, :cond_0

    .line 10
    .line 11
    check-cast p1, Ljava/util/List;

    .line 12
    .line 13
    iget-object v0, p0, La0;->a:[Ljava/lang/Object;

    .line 14
    .line 15
    iget v2, p0, La0;->c:I

    .line 16
    .line 17
    invoke-interface {p1}, Ljava/util/List;->size()I

    .line 18
    .line 19
    .line 20
    move-result v3

    .line 21
    if-ne v2, v3, :cond_0

    .line 22
    .line 23
    move v3, v1

    .line 24
    :goto_0
    if-ge v3, v2, :cond_1

    .line 25
    .line 26
    iget v4, p0, La0;->b:I

    .line 27
    .line 28
    add-int/2addr v4, v3

    .line 29
    aget-object v4, v0, v4

    .line 30
    .line 31
    invoke-interface {p1, v3}, Ljava/util/List;->get(I)Ljava/lang/Object;

    .line 32
    .line 33
    .line 34
    move-result-object v5

    .line 35
    invoke-static {v4, v5}, Lv;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 36
    .line 37
    .line 38
    move-result v4

    .line 39
    if-eqz v4, :cond_0

    .line 40
    .line 41
    add-int/lit8 v3, v3, 0x1

    .line 42
    .line 43
    goto :goto_0

    .line 44
    :cond_0
    return v1

    .line 45
    :cond_1
    const/4 p0, 0x1

    .line 46
    return p0
.end method

.method public final f()V
    .registers 2

    .line 1
    iget-object v0, p0, La0;->e:Lb0;

    .line 2
    .line 3
    invoke-static {v0}, Lb0;->c(Lb0;)I

    .line 4
    .line 5
    .line 6
    move-result v0

    .line 7
    iget p0, p0, Ljava/util/AbstractList;->modCount:I

    .line 8
    .line 9
    if-ne v0, p0, :cond_0

    .line 10
    .line 11
    return-void

    .line 12
    :cond_0
    new-instance p0, Ljava/util/ConcurrentModificationException;

    .line 13
    .line 14
    invoke-direct {p0}, Ljava/util/ConcurrentModificationException;-><init>()V

    .line 15
    .line 16
    .line 17
    throw p0
.end method

.method public final g()V
    .registers 1

    .line 1
    iget-object p0, p0, La0;->e:Lb0;

    .line 2
    .line 3
    iget-boolean p0, p0, Lb0;->c:Z

    .line 4
    .line 5
    if-nez p0, :cond_0

    .line 6
    .line 7
    return-void

    .line 8
    :cond_0
    new-instance p0, Ljava/lang/UnsupportedOperationException;

    .line 9
    .line 10
    invoke-direct {p0}, Ljava/lang/UnsupportedOperationException;-><init>()V

    .line 11
    .line 12
    .line 13
    throw p0
.end method

.method public final get(I)Ljava/lang/Object;
    .registers 4

    .line 1
    invoke-virtual {p0}, La0;->f()V

    .line 2
    .line 3
    .line 4
    iget v0, p0, La0;->c:I

    .line 5
    .line 6
    if-ltz p1, :cond_0

    .line 7
    .line 8
    if-ge p1, v0, :cond_0

    .line 9
    .line 10
    iget-object v0, p0, La0;->a:[Ljava/lang/Object;

    .line 11
    .line 12
    iget p0, p0, La0;->b:I

    .line 13
    .line 14
    add-int/2addr p0, p1

    .line 15
    aget-object p0, v0, p0

    .line 16
    .line 17
    return-object p0

    .line 18
    :cond_0
    const-string p0, "index: "

    .line 19
    .line 20
    const-string v1, ", size: "

    .line 21
    .line 22
    invoke-static {p0, p1, v1, v0}, Ln;->a(Ljava/lang/String;ILjava/lang/Object;I)V

    .line 23
    .line 24
    .line 25
    const/4 p0, 0x0

    .line 26
    return-object p0
.end method

.method public final h(I)Ljava/lang/Object;
    .registers 3

    .line 1
    iget v0, p0, Ljava/util/AbstractList;->modCount:I

    .line 2
    .line 3
    add-int/lit8 v0, v0, 0x1

    .line 4
    .line 5
    iput v0, p0, Ljava/util/AbstractList;->modCount:I

    .line 6
    .line 7
    iget-object v0, p0, La0;->d:La0;

    .line 8
    .line 9
    if-eqz v0, :cond_0

    .line 10
    .line 11
    invoke-virtual {v0, p1}, La0;->h(I)Ljava/lang/Object;

    .line 12
    .line 13
    .line 14
    move-result-object p1

    .line 15
    goto :goto_0

    .line 16
    :cond_0
    sget-object v0, Lb0;->d:Lb0;

    .line 17
    .line 18
    iget-object v0, p0, La0;->e:Lb0;

    .line 19
    .line 20
    invoke-virtual {v0, p1}, Lb0;->h(I)Ljava/lang/Object;

    .line 21
    .line 22
    .line 23
    move-result-object p1

    .line 24
    :goto_0
    iget v0, p0, La0;->c:I

    .line 25
    .line 26
    add-int/lit8 v0, v0, -0x1

    .line 27
    .line 28
    iput v0, p0, La0;->c:I

    .line 29
    .line 30
    return-object p1
.end method

.method public final hashCode()I
    .registers 7

    .line 1
    invoke-virtual {p0}, La0;->f()V

    .line 2
    .line 3
    .line 4
    iget-object v0, p0, La0;->a:[Ljava/lang/Object;

    .line 5
    .line 6
    iget v1, p0, La0;->c:I

    .line 7
    .line 8
    const/4 v2, 0x1

    .line 9
    const/4 v3, 0x0

    .line 10
    move v4, v3

    .line 11
    :goto_0
    if-ge v4, v1, :cond_1

    .line 12
    .line 13
    iget v5, p0, La0;->b:I

    .line 14
    .line 15
    add-int/2addr v5, v4

    .line 16
    aget-object v5, v0, v5

    .line 17
    .line 18
    mul-int/lit8 v2, v2, 0x1f

    .line 19
    .line 20
    if-eqz v5, :cond_0

    .line 21
    .line 22
    invoke-virtual {v5}, Ljava/lang/Object;->hashCode()I

    .line 23
    .line 24
    .line 25
    move-result v5

    .line 26
    goto :goto_1

    .line 27
    :cond_0
    move v5, v3

    .line 28
    :goto_1
    add-int/2addr v2, v5

    .line 29
    add-int/lit8 v4, v4, 0x1

    .line 30
    .line 31
    goto :goto_0

    .line 32
    :cond_1
    return v2
.end method

.method public final i(II)V
    .registers 4

    .line 1
    if-lez p2, :cond_0

    .line 2
    .line 3
    iget v0, p0, Ljava/util/AbstractList;->modCount:I

    .line 4
    .line 5
    add-int/lit8 v0, v0, 0x1

    .line 6
    .line 7
    iput v0, p0, Ljava/util/AbstractList;->modCount:I

    .line 8
    .line 9
    :cond_0
    iget-object v0, p0, La0;->d:La0;

    .line 10
    .line 11
    if-eqz v0, :cond_1

    .line 12
    .line 13
    invoke-virtual {v0, p1, p2}, La0;->i(II)V

    .line 14
    .line 15
    .line 16
    goto :goto_0

    .line 17
    :cond_1
    sget-object v0, Lb0;->d:Lb0;

    .line 18
    .line 19
    iget-object v0, p0, La0;->e:Lb0;

    .line 20
    .line 21
    invoke-virtual {v0, p1, p2}, Lb0;->i(II)V

    .line 22
    .line 23
    .line 24
    :goto_0
    iget p1, p0, La0;->c:I

    .line 25
    .line 26
    sub-int/2addr p1, p2

    .line 27
    iput p1, p0, La0;->c:I

    .line 28
    .line 29
    return-void
.end method

.method public final indexOf(Ljava/lang/Object;)I
    .registers 5

    .line 1
    invoke-virtual {p0}, La0;->f()V

    .line 2
    .line 3
    .line 4
    const/4 v0, 0x0

    .line 5
    :goto_0
    iget v1, p0, La0;->c:I

    .line 6
    .line 7
    if-ge v0, v1, :cond_1

    .line 8
    .line 9
    iget-object v1, p0, La0;->a:[Ljava/lang/Object;

    .line 10
    .line 11
    iget v2, p0, La0;->b:I

    .line 12
    .line 13
    add-int/2addr v2, v0

    .line 14
    aget-object v1, v1, v2

    .line 15
    .line 16
    invoke-static {v1, p1}, Lv;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 17
    .line 18
    .line 19
    move-result v1

    .line 20
    if-eqz v1, :cond_0

    .line 21
    .line 22
    return v0

    .line 23
    :cond_0
    add-int/lit8 v0, v0, 0x1

    .line 24
    .line 25
    goto :goto_0

    .line 26
    :cond_1
    const/4 p0, -0x1

    .line 27
    return p0
.end method

.method public final isEmpty()Z
    .registers 1

    .line 1
    invoke-virtual {p0}, La0;->f()V

    .line 2
    .line 3
    .line 4
    iget p0, p0, La0;->c:I

    .line 5
    .line 6
    if-nez p0, :cond_0

    .line 7
    .line 8
    const/4 p0, 0x1

    .line 9
    return p0

    .line 10
    :cond_0
    const/4 p0, 0x0

    .line 11
    return p0
.end method

.method public final iterator()Ljava/util/Iterator;
    .registers 2

    .line 1
    const/4 v0, 0x0

    .line 2
    invoke-virtual {p0, v0}, La0;->listIterator(I)Ljava/util/ListIterator;

    .line 3
    .line 4
    .line 5
    move-result-object p0

    .line 6
    return-object p0
.end method

.method public final j(IILjava/util/Collection;Z)I
    .registers 6

    .line 1
    iget-object v0, p0, La0;->d:La0;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    invoke-virtual {v0, p1, p2, p3, p4}, La0;->j(IILjava/util/Collection;Z)I

    .line 6
    .line 7
    .line 8
    move-result p1

    .line 9
    goto :goto_0

    .line 10
    :cond_0
    sget-object v0, Lb0;->d:Lb0;

    .line 11
    .line 12
    iget-object v0, p0, La0;->e:Lb0;

    .line 13
    .line 14
    invoke-virtual {v0, p1, p2, p3, p4}, Lb0;->j(IILjava/util/Collection;Z)I

    .line 15
    .line 16
    .line 17
    move-result p1

    .line 18
    :goto_0
    if-lez p1, :cond_1

    .line 19
    .line 20
    iget p2, p0, Ljava/util/AbstractList;->modCount:I

    .line 21
    .line 22
    add-int/lit8 p2, p2, 0x1

    .line 23
    .line 24
    iput p2, p0, Ljava/util/AbstractList;->modCount:I

    .line 25
    .line 26
    :cond_1
    iget p2, p0, La0;->c:I

    .line 27
    .line 28
    sub-int/2addr p2, p1

    .line 29
    iput p2, p0, La0;->c:I

    .line 30
    .line 31
    return p1
.end method

.method public final lastIndexOf(Ljava/lang/Object;)I
    .registers 5

    .line 1
    invoke-virtual {p0}, La0;->f()V

    .line 2
    .line 3
    .line 4
    iget v0, p0, La0;->c:I

    .line 5
    .line 6
    add-int/lit8 v0, v0, -0x1

    .line 7
    .line 8
    :goto_0
    if-ltz v0, :cond_1

    .line 9
    .line 10
    iget-object v1, p0, La0;->a:[Ljava/lang/Object;

    .line 11
    .line 12
    iget v2, p0, La0;->b:I

    .line 13
    .line 14
    add-int/2addr v2, v0

    .line 15
    aget-object v1, v1, v2

    .line 16
    .line 17
    invoke-static {v1, p1}, Lv;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 18
    .line 19
    .line 20
    move-result v1

    .line 21
    if-eqz v1, :cond_0

    .line 22
    .line 23
    return v0

    .line 24
    :cond_0
    add-int/lit8 v0, v0, -0x1

    .line 25
    .line 26
    goto :goto_0

    .line 27
    :cond_1
    const/4 p0, -0x1

    .line 28
    return p0
.end method

.method public final listIterator()Ljava/util/ListIterator;
    .registers 2

    const/4 v0, 0x0

    .line 25
    invoke-virtual {p0, v0}, La0;->listIterator(I)Ljava/util/ListIterator;

    move-result-object p0

    return-object p0
.end method

.method public final listIterator(I)Ljava/util/ListIterator;
    .registers 4

    .line 1
    invoke-virtual {p0}, La0;->f()V

    .line 2
    .line 3
    .line 4
    iget v0, p0, La0;->c:I

    .line 5
    .line 6
    if-ltz p1, :cond_0

    .line 7
    .line 8
    if-gt p1, v0, :cond_0

    .line 9
    .line 10
    new-instance v0, Lz;

    .line 11
    .line 12
    invoke-direct {v0, p0, p1}, Lz;-><init>(La0;I)V

    .line 13
    .line 14
    .line 15
    return-object v0

    .line 16
    :cond_0
    const-string p0, "index: "

    .line 17
    .line 18
    const-string v1, ", size: "

    .line 19
    .line 20
    invoke-static {p0, p1, v1, v0}, Ln;->a(Ljava/lang/String;ILjava/lang/Object;I)V

    .line 21
    .line 22
    .line 23
    const/4 p0, 0x0

    .line 24
    return-object p0
.end method

.method public final remove(Ljava/lang/Object;)Z
    .registers 2

    .line 1
    invoke-virtual {p0}, La0;->g()V

    .line 2
    .line 3
    .line 4
    invoke-virtual {p0}, La0;->f()V

    .line 5
    .line 6
    .line 7
    invoke-virtual {p0, p1}, La0;->indexOf(Ljava/lang/Object;)I

    .line 8
    .line 9
    .line 10
    move-result p1

    .line 11
    if-ltz p1, :cond_0

    .line 12
    .line 13
    invoke-virtual {p0, p1}, La0;->b(I)Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    const/4 p0, 0x1

    .line 17
    return p0

    .line 18
    :cond_0
    const/4 p0, 0x0

    .line 19
    return p0
.end method

.method public final removeAll(Ljava/util/Collection;)Z
    .registers 5

    .line 1
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    invoke-virtual {p0}, La0;->g()V

    .line 5
    .line 6
    .line 7
    invoke-virtual {p0}, La0;->f()V

    .line 8
    .line 9
    .line 10
    iget v0, p0, La0;->c:I

    .line 11
    .line 12
    iget v1, p0, La0;->b:I

    .line 13
    .line 14
    const/4 v2, 0x0

    .line 15
    invoke-virtual {p0, v1, v0, p1, v2}, La0;->j(IILjava/util/Collection;Z)I

    .line 16
    .line 17
    .line 18
    move-result p0

    .line 19
    if-lez p0, :cond_0

    .line 20
    .line 21
    const/4 p0, 0x1

    .line 22
    return p0

    .line 23
    :cond_0
    return v2
.end method

.method public final retainAll(Ljava/util/Collection;)Z
    .registers 5

    .line 1
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    invoke-virtual {p0}, La0;->g()V

    .line 5
    .line 6
    .line 7
    invoke-virtual {p0}, La0;->f()V

    .line 8
    .line 9
    .line 10
    iget v0, p0, La0;->c:I

    .line 11
    .line 12
    iget v1, p0, La0;->b:I

    .line 13
    .line 14
    const/4 v2, 0x1

    .line 15
    invoke-virtual {p0, v1, v0, p1, v2}, La0;->j(IILjava/util/Collection;Z)I

    .line 16
    .line 17
    .line 18
    move-result p0

    .line 19
    if-lez p0, :cond_0

    .line 20
    .line 21
    return v2

    .line 22
    :cond_0
    const/4 p0, 0x0

    .line 23
    return p0
.end method

.method public final set(ILjava/lang/Object;)Ljava/lang/Object;
    .registers 5

    .line 1
    invoke-virtual {p0}, La0;->g()V

    .line 2
    .line 3
    .line 4
    invoke-virtual {p0}, La0;->f()V

    .line 5
    .line 6
    .line 7
    iget v0, p0, La0;->c:I

    .line 8
    .line 9
    if-ltz p1, :cond_0

    .line 10
    .line 11
    if-ge p1, v0, :cond_0

    .line 12
    .line 13
    iget-object v0, p0, La0;->a:[Ljava/lang/Object;

    .line 14
    .line 15
    iget p0, p0, La0;->b:I

    .line 16
    .line 17
    add-int v1, p0, p1

    .line 18
    .line 19
    aget-object v1, v0, v1

    .line 20
    .line 21
    add-int/2addr p0, p1

    .line 22
    aput-object p2, v0, p0

    .line 23
    .line 24
    return-object v1

    .line 25
    :cond_0
    const-string p0, "index: "

    .line 26
    .line 27
    const-string p2, ", size: "

    .line 28
    .line 29
    invoke-static {p0, p1, p2, v0}, Ln;->a(Ljava/lang/String;ILjava/lang/Object;I)V

    .line 30
    .line 31
    .line 32
    const/4 p0, 0x0

    .line 33
    return-object p0
.end method

.method public final subList(II)Ljava/util/List;
    .registers 10

    .line 1
    iget v0, p0, La0;->c:I

    .line 2
    .line 3
    invoke-static {p1, p2, v0}, Lv;->b(III)V

    .line 4
    .line 5
    .line 6
    new-instance v1, La0;

    .line 7
    .line 8
    iget-object v2, p0, La0;->a:[Ljava/lang/Object;

    .line 9
    .line 10
    iget v0, p0, La0;->b:I

    .line 11
    .line 12
    add-int v3, v0, p1

    .line 13
    .line 14
    sub-int v4, p2, p1

    .line 15
    .line 16
    iget-object v6, p0, La0;->e:Lb0;

    .line 17
    .line 18
    move-object v5, p0

    .line 19
    invoke-direct/range {v1 .. v6}, La0;-><init>([Ljava/lang/Object;IILa0;Lb0;)V

    .line 20
    .line 21
    .line 22
    return-object v1
.end method

.method public final toArray()[Ljava/lang/Object;
    .registers 3

    .line 43
    invoke-virtual {p0}, La0;->f()V

    .line 44
    iget-object v0, p0, La0;->a:[Ljava/lang/Object;

    iget v1, p0, La0;->c:I

    iget p0, p0, La0;->b:I

    add-int/2addr v1, p0

    invoke-static {v0, p0, v1}, Lc;->c([Ljava/lang/Object;II)[Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public final toArray([Ljava/lang/Object;)[Ljava/lang/Object;
    .registers 6

    .line 1
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    invoke-virtual {p0}, La0;->f()V

    .line 5
    .line 6
    .line 7
    array-length v0, p1

    .line 8
    iget v1, p0, La0;->c:I

    .line 9
    .line 10
    iget-object v2, p0, La0;->a:[Ljava/lang/Object;

    .line 11
    .line 12
    iget v3, p0, La0;->b:I

    .line 13
    .line 14
    if-ge v0, v1, :cond_0

    .line 15
    .line 16
    add-int/2addr v1, v3

    .line 17
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 18
    .line 19
    .line 20
    move-result-object p0

    .line 21
    invoke-static {v2, v3, v1, p0}, Ljava/util/Arrays;->copyOfRange([Ljava/lang/Object;IILjava/lang/Class;)[Ljava/lang/Object;

    .line 22
    .line 23
    .line 24
    move-result-object p0

    .line 25
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 26
    .line 27
    .line 28
    return-object p0

    .line 29
    :cond_0
    const/4 v0, 0x0

    .line 30
    add-int/2addr v1, v3

    .line 31
    invoke-static {v2, p1, v0, v3, v1}, Lc;->b([Ljava/lang/Object;[Ljava/lang/Object;III)V

    .line 32
    .line 33
    .line 34
    iget p0, p0, La0;->c:I

    .line 35
    .line 36
    array-length v0, p1

    .line 37
    if-ge p0, v0, :cond_1

    .line 38
    .line 39
    const/4 v0, 0x0

    .line 40
    aput-object v0, p1, p0

    .line 41
    .line 42
    :cond_1
    return-object p1
.end method

.method public final toString()Ljava/lang/String;
    .registers 4

    .line 1
    invoke-virtual {p0}, La0;->f()V

    .line 2
    .line 3
    .line 4
    iget-object v0, p0, La0;->a:[Ljava/lang/Object;

    .line 5
    .line 6
    iget v1, p0, La0;->b:I

    .line 7
    .line 8
    iget v2, p0, La0;->c:I

    .line 9
    .line 10
    invoke-static {v0, v1, v2, p0}, Lc;->f([Ljava/lang/Object;IILa;)Ljava/lang/String;

    .line 11
    .line 12
    .line 13
    move-result-object p0

    .line 14
    return-object p0
.end method
