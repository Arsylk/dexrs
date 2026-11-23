.class public final Li5;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"

# interfaces
.implements Ljava/util/Iterator;
.implements Lb3;


# instance fields
.field public final a:[Lj7;

.field public b:I

.field public c:Z


# direct methods
.method public constructor <init>([Lj7;)V
    .registers 4

    .line 1
    sget-object v0, Li7;->b:Li7;

    .line 2
    .line 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 4
    .line 5
    .line 6
    iput-object p1, p0, Li5;->a:[Lj7;

    .line 7
    .line 8
    const/4 v1, 0x1

    .line 9
    iput-boolean v1, p0, Li5;->c:Z

    .line 10
    .line 11
    const/4 v1, 0x0

    .line 12
    aget-object p1, p1, v1

    .line 13
    .line 14
    iget-object v0, v0, Li7;->a:[Ljava/lang/Object;

    .line 15
    .line 16
    iput-object v0, p1, Lj7;->a:[Ljava/lang/Object;

    .line 17
    .line 18
    iput v1, p1, Lj7;->b:I

    .line 19
    .line 20
    iput v1, p1, Lj7;->c:I

    .line 21
    .line 22
    iput v1, p0, Li5;->b:I

    .line 23
    .line 24
    invoke-virtual {p0}, Li5;->a()V

    .line 25
    .line 26
    .line 27
    return-void
.end method


# virtual methods
.method public final a()V
    .registers 9

    .line 1
    iget v0, p0, Li5;->b:I

    .line 2
    .line 3
    iget-object v1, p0, Li5;->a:[Lj7;

    .line 4
    .line 5
    aget-object v2, v1, v0

    .line 6
    .line 7
    iget v3, v2, Lj7;->c:I

    .line 8
    .line 9
    iget v2, v2, Lj7;->b:I

    .line 10
    .line 11
    if-ge v3, v2, :cond_0

    .line 12
    .line 13
    return-void

    .line 14
    :cond_0
    :goto_0
    const/4 v2, 0x0

    .line 15
    const/4 v3, -0x1

    .line 16
    if-ge v3, v0, :cond_4

    .line 17
    .line 18
    invoke-virtual {p0, v0}, Li5;->b(I)I

    .line 19
    .line 20
    .line 21
    move-result v4

    .line 22
    if-ne v4, v3, :cond_1

    .line 23
    .line 24
    aget-object v5, v1, v0

    .line 25
    .line 26
    iget v6, v5, Lj7;->c:I

    .line 27
    .line 28
    iget-object v7, v5, Lj7;->a:[Ljava/lang/Object;

    .line 29
    .line 30
    array-length v7, v7

    .line 31
    if-ge v6, v7, :cond_1

    .line 32
    .line 33
    add-int/lit8 v6, v6, 0x1

    .line 34
    .line 35
    iput v6, v5, Lj7;->c:I

    .line 36
    .line 37
    invoke-virtual {p0, v0}, Li5;->b(I)I

    .line 38
    .line 39
    .line 40
    move-result v4

    .line 41
    :cond_1
    if-eq v4, v3, :cond_2

    .line 42
    .line 43
    iput v4, p0, Li5;->b:I

    .line 44
    .line 45
    return-void

    .line 46
    :cond_2
    if-lez v0, :cond_3

    .line 47
    .line 48
    add-int/lit8 v3, v0, -0x1

    .line 49
    .line 50
    aget-object v3, v1, v3

    .line 51
    .line 52
    iget v4, v3, Lj7;->c:I

    .line 53
    .line 54
    add-int/lit8 v4, v4, 0x1

    .line 55
    .line 56
    iput v4, v3, Lj7;->c:I

    .line 57
    .line 58
    :cond_3
    aget-object v3, v1, v0

    .line 59
    .line 60
    sget-object v4, Li7;->b:Li7;

    .line 61
    .line 62
    iget-object v4, v4, Li7;->a:[Ljava/lang/Object;

    .line 63
    .line 64
    iput-object v4, v3, Lj7;->a:[Ljava/lang/Object;

    .line 65
    .line 66
    iput v2, v3, Lj7;->b:I

    .line 67
    .line 68
    iput v2, v3, Lj7;->c:I

    .line 69
    .line 70
    add-int/lit8 v0, v0, -0x1

    .line 71
    .line 72
    goto :goto_0

    .line 73
    :cond_4
    iput-boolean v2, p0, Li5;->c:Z

    .line 74
    .line 75
    return-void
.end method

.method public final b(I)I
    .registers 6

    .line 1
    iget-object v0, p0, Li5;->a:[Lj7;

    .line 2
    .line 3
    aget-object v1, v0, p1

    .line 4
    .line 5
    iget v2, v1, Lj7;->c:I

    .line 6
    .line 7
    iget v3, v1, Lj7;->b:I

    .line 8
    .line 9
    if-ge v2, v3, :cond_0

    .line 10
    .line 11
    return p1

    .line 12
    :cond_0
    iget-object v3, v1, Lj7;->a:[Ljava/lang/Object;

    .line 13
    .line 14
    array-length v3, v3

    .line 15
    if-ge v2, v3, :cond_2

    .line 16
    .line 17
    invoke-virtual {v1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 18
    .line 19
    .line 20
    iget-object v2, v1, Lj7;->a:[Ljava/lang/Object;

    .line 21
    .line 22
    iget v1, v1, Lj7;->c:I

    .line 23
    .line 24
    aget-object v1, v2, v1

    .line 25
    .line 26
    invoke-virtual {v1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 27
    .line 28
    .line 29
    check-cast v1, Li7;

    .line 30
    .line 31
    iget-object v1, v1, Li7;->a:[Ljava/lang/Object;

    .line 32
    .line 33
    const/4 v2, 0x6

    .line 34
    const/4 v3, 0x0

    .line 35
    if-ne p1, v2, :cond_1

    .line 36
    .line 37
    add-int/lit8 v2, p1, 0x1

    .line 38
    .line 39
    aget-object v0, v0, v2

    .line 40
    .line 41
    array-length v2, v1

    .line 42
    iput-object v1, v0, Lj7;->a:[Ljava/lang/Object;

    .line 43
    .line 44
    iput v2, v0, Lj7;->b:I

    .line 45
    .line 46
    iput v3, v0, Lj7;->c:I

    .line 47
    .line 48
    goto :goto_0

    .line 49
    :cond_1
    add-int/lit8 v2, p1, 0x1

    .line 50
    .line 51
    aget-object v0, v0, v2

    .line 52
    .line 53
    iput-object v1, v0, Lj7;->a:[Ljava/lang/Object;

    .line 54
    .line 55
    iput v3, v0, Lj7;->b:I

    .line 56
    .line 57
    iput v3, v0, Lj7;->c:I

    .line 58
    .line 59
    :goto_0
    add-int/lit8 p1, p1, 0x1

    .line 60
    .line 61
    invoke-virtual {p0, p1}, Li5;->b(I)I

    .line 62
    .line 63
    .line 64
    move-result p0

    .line 65
    return p0

    .line 66
    :cond_2
    const/4 p0, -0x1

    .line 67
    return p0
.end method

.method public final hasNext()Z
    .registers 1

    .line 1
    iget-boolean p0, p0, Li5;->c:Z

    .line 2
    .line 3
    return p0
.end method

.method public final next()Ljava/lang/Object;
    .registers 3

    .line 1
    iget-boolean v0, p0, Li5;->c:Z

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    iget-object v0, p0, Li5;->a:[Lj7;

    .line 6
    .line 7
    iget v1, p0, Li5;->b:I

    .line 8
    .line 9
    aget-object v0, v0, v1

    .line 10
    .line 11
    invoke-interface {v0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 12
    .line 13
    .line 14
    move-result-object v0

    .line 15
    invoke-virtual {p0}, Li5;->a()V

    .line 16
    .line 17
    .line 18
    return-object v0

    .line 19
    :cond_0
    new-instance p0, Ljava/util/NoSuchElementException;

    .line 20
    .line 21
    invoke-direct {p0}, Ljava/util/NoSuchElementException;-><init>()V

    .line 22
    .line 23
    .line 24
    throw p0
.end method

.method public final remove()V
    .registers 2

    .line 1
    new-instance p0, Ljava/lang/UnsupportedOperationException;

    .line 2
    .line 3
    const-string v0, "Operation is not supported for read-only collection"

    .line 4
    .line 5
    invoke-direct {p0, v0}, Ljava/lang/UnsupportedOperationException;-><init>(Ljava/lang/String;)V

    .line 6
    .line 7
    .line 8
    throw p0
.end method
