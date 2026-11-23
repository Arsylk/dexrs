.class public final Lb;
.super Ljava/lang/Object;
.source "r8-map-id-3762d81cff02a3e3298225f6b0da586982ce1a860e6807518b5eaeaaea53a226"

# interfaces
.implements Ljava/lang/Iterable;


# instance fields
.field public final a:B

.field public final b:I


# direct methods
.method public constructor <init>(II)V
    .registers 3

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-byte p1, p0, Lb;->a:B

    .line 5
    .line 6
    if-ge p1, p2, :cond_0

    .line 7
    .line 8
    add-int/lit8 p2, p2, 0x0

    .line 9
    .line 10
    :cond_0
    iput p2, p0, Lb;->b:I

    .line 11
    .line 12
    return-void
.end method


# virtual methods
.method public final equals(Ljava/lang/Object;)Z
    .registers 5

    .line 1
    instance-of v0, p1, Lb;

    .line 2
    .line 3
    if-eqz v0, :cond_2

    .line 4
    .line 5
    iget-byte v0, p0, Lb;->a:B

    .line 6
    .line 7
    iget p0, p0, Lb;->b:I

    .line 8
    .line 9
    if-le v0, p0, :cond_0

    .line 10
    .line 11
    move-object v1, p1

    .line 12
    check-cast v1, Lb;

    .line 13
    .line 14
    iget-byte v2, v1, Lb;->a:B

    .line 15
    .line 16
    iget v1, v1, Lb;->b:I

    .line 17
    .line 18
    if-gt v2, v1, :cond_1

    .line 19
    .line 20
    :cond_0
    check-cast p1, Lb;

    .line 21
    .line 22
    iget-byte v1, p1, Lb;->a:B

    .line 23
    .line 24
    if-ne v0, v1, :cond_2

    .line 25
    .line 26
    iget p1, p1, Lb;->b:I

    .line 27
    .line 28
    if-ne p0, p1, :cond_2

    .line 29
    .line 30
    :cond_1
    const/4 p0, 0x1

    .line 31
    return p0

    .line 32
    :cond_2
    const/4 p0, 0x0

    .line 33
    return p0
.end method

.method public final hashCode()I
    .registers 2

    .line 1
    iget-byte v0, p0, Lb;->a:B

    .line 2
    .line 3
    iget p0, p0, Lb;->b:I

    .line 4
    .line 5
    if-le v0, p0, :cond_0

    .line 6
    .line 7
    const/4 p0, -0x1

    .line 8
    return p0

    .line 9
    :cond_0
    mul-int/lit8 v0, v0, 0x1f

    .line 10
    .line 11
    add-int/2addr v0, p0

    .line 12
    return v0
.end method

.method public final iterator()Ljava/util/Iterator;
    .registers 3

    .line 1
    new-instance v0, La;

    .line 2
    .line 3
    iget-byte v1, p0, Lb;->a:B

    .line 4
    .line 5
    iget p0, p0, Lb;->b:I

    .line 6
    .line 7
    invoke-direct {v0, v1, p0}, La;-><init>(II)V

    .line 8
    .line 9
    .line 10
    return-object v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 3

    .line 1
    new-instance v0, Ljava/lang/StringBuilder;

    .line 2
    .line 3
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 4
    .line 5
    .line 6
    iget-byte v1, p0, Lb;->a:B

    .line 7
    .line 8
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 9
    .line 10
    .line 11
    const-string v1, ".."

    .line 12
    .line 13
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 14
    .line 15
    .line 16
    iget p0, p0, Lb;->b:I

    .line 17
    .line 18
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 19
    .line 20
    .line 21
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 22
    .line 23
    .line 24
    move-result-object p0

    .line 25
    return-object p0
.end method
