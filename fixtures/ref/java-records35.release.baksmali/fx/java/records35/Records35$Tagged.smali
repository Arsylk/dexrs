.class public final Lfx/java/records35/Records35$Tagged;
.super Ljava/lang/Record;
.source "Records35.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/records35/Records35;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Tagged"
.end annotation


# instance fields
.field private final stamp:J

.field private final tag:Ljava/lang/String;


# direct methods
.method private synthetic $record$equals(Ljava/lang/Object;)Z
    .registers 6

    instance-of v0, p1, Lfx/java/records35/Records35$Tagged;

    if-eqz v0, :cond_0

    check-cast p1, Lfx/java/records35/Records35$Tagged;

    iget-wide v0, p0, Lfx/java/records35/Records35$Tagged;->stamp:J

    iget-wide v2, p1, Lfx/java/records35/Records35$Tagged;->stamp:J

    cmp-long v0, v0, v2

    if-nez v0, :cond_0

    iget-object p0, p0, Lfx/java/records35/Records35$Tagged;->tag:Ljava/lang/String;

    iget-object p1, p1, Lfx/java/records35/Records35$Tagged;->tag:Ljava/lang/String;

    invoke-static {p0, p1}, Ljava/util/Objects;->equals(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result p0

    if-eqz p0, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 4

    iget-object v0, p0, Lfx/java/records35/Records35$Tagged;->tag:Ljava/lang/String;

    iget-wide v1, p0, Lfx/java/records35/Records35$Tagged;->stamp:J

    invoke-static {v1, v2}, Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;

    move-result-object p0

    filled-new-array {v0, p0}, [Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public constructor <init>(Ljava/lang/String;J)V
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "tag",
            "stamp"
        }
    .end annotation

    .line 29
    invoke-direct {p0}, Ljava/lang/Record;-><init>()V

    iput-object p1, p0, Lfx/java/records35/Records35$Tagged;->tag:Ljava/lang/String;

    iput-wide p2, p0, Lfx/java/records35/Records35$Tagged;->stamp:J

    return-void
.end method

.method public static of(Ljava/lang/String;)Lfx/java/records35/Records35$Tagged;
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "tag"
        }
    .end annotation

    .line 31
    new-instance v0, Lfx/java/records35/Records35$Tagged;

    invoke-static {p0}, Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v1

    check-cast v1, Ljava/lang/String;

    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result p0

    int-to-long v2, p0

    invoke-direct {v0, v1, v2, v3}, Lfx/java/records35/Records35$Tagged;-><init>(Ljava/lang/String;J)V

    return-object v0
.end method


# virtual methods
.method public final equals(Ljava/lang/Object;)Z
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 29
    invoke-direct {p0, p1}, Lfx/java/records35/Records35$Tagged;->$record$equals(Ljava/lang/Object;)Z

    move-result p0

    return p0
.end method

.method public final hashCode()I
    .registers 3

    .line 29
    iget-wide v0, p0, Lfx/java/records35/Records35$Tagged;->stamp:J

    iget-object p0, p0, Lfx/java/records35/Records35$Tagged;->tag:Ljava/lang/String;

    invoke-static {v0, v1, p0}, Lfx/java/records35/Records35$Range$0;->m(JLjava/lang/Object;)I

    move-result p0

    return p0
.end method

.method public stamp()J
    .registers 3

    .line 29
    iget-wide v0, p0, Lfx/java/records35/Records35$Tagged;->stamp:J

    return-wide v0
.end method

.method public tag()Ljava/lang/String;
    .registers 1

    .line 29
    iget-object p0, p0, Lfx/java/records35/Records35$Tagged;->tag:Ljava/lang/String;

    return-object p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 3

    .line 29
    invoke-direct {p0}, Lfx/java/records35/Records35$Tagged;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object p0

    const-class v0, Lfx/java/records35/Records35$Tagged;

    const-string v1, "tag;stamp"

    invoke-static {p0, v0, v1}, Lfx/java/records35/Records35$Range$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
