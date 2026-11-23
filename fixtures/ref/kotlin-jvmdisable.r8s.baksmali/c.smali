.class public final Lc;
.super Ljava/lang/Object;
.source "r8-map-id-ca9ed3e885701b8e1ae0c8d9189edd527ba383fd6810864b3bf0416ff7f20454"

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
    iput-byte p1, p0, Lc;->a:B

    .line 5
    .line 6
    if-ge p1, p2, :cond_0

    .line 7
    .line 8
    add-int/lit8 p2, p2, 0x0

    .line 9
    .line 10
    :cond_0
    iput p2, p0, Lc;->b:I

    .line 11
    .line 12
    return-void
.end method


# virtual methods
.method public final equals(Ljava/lang/Object;)Z
    .registers 5

    .line 1
    instance-of v0, p1, Lc;

    if-eqz v0, :cond_2

    .line 2
    iget-byte v0, p0, Lc;->a:B

    iget p0, p0, Lc;->b:I

    if-le v0, p0, :cond_0

    .line 3
    move-object v1, p1

    check-cast v1, Lc;

    .line 4
    iget-byte v2, v1, Lc;->a:B

    .line 5
    iget v1, v1, Lc;->b:I

    if-gt v2, v1, :cond_1

    .line 6
    :cond_0
    check-cast p1, Lc;

    .line 7
    iget-byte v1, p1, Lc;->a:B

    if-ne v0, v1, :cond_2

    .line 8
    iget p1, p1, Lc;->b:I

    if-ne p0, p1, :cond_2

    :cond_1
    const/4 p0, 0x1

    return p0

    :cond_2
    const/4 p0, 0x0

    return p0
.end method

.method public final hashCode()I
    .registers 2

    .line 1
    iget-byte v0, p0, Lc;->a:B

    .line 2
    .line 3
    iget p0, p0, Lc;->b:I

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
    new-instance v0, Lb;

    .line 2
    .line 3
    iget-byte v1, p0, Lc;->a:B

    .line 4
    .line 5
    iget p0, p0, Lc;->b:I

    .line 6
    .line 7
    invoke-direct {v0, v1, p0}, Lb;-><init>(II)V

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
    iget-byte v1, p0, Lc;->a:B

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
    iget p0, p0, Lc;->b:I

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
