.class public final Lfx/java/records34/Records34$Interval;
.super Ljava/lang/Record;
.source "Records34.java"

# interfaces
.implements Lfx/java/records34/Records34$Span;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/records34/Records34;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Interval"
.end annotation

.annotation system Ldalvik/annotation/Record;
    componentAnnotationVisibilities = {
        {},
        {}
    }
    componentAnnotations = {
        {},
        {}
    }
    componentNames = {
        "start",
        "end"
    }
    componentSignatures = {
        null,
        null
    }
    componentTypes = {
        I,
        I
    }
.end annotation


# instance fields
.field private final end:I

.field private final start:I


# direct methods
.method public constructor <init>(II)V
    .registers 6
    .param p1, "start"    # I
    .param p2, "end"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x8000,
            0x8000
        }
        names = {
            "start",
            "end"
        }
    .end annotation

    .line 37
    invoke-direct {p0}, Ljava/lang/Record;-><init>()V

    .line 38
    if-lt p2, p1, :cond_0

    .line 37
    iput p1, p0, Lfx/java/records34/Records34$Interval;->start:I

    iput p2, p0, Lfx/java/records34/Records34$Interval;->end:I

    .line 41
    return-void

    .line 39
    :cond_0
    new-instance v0, Ljava/lang/IllegalArgumentException;

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    const-string v2, "end < start: "

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, p2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    const-string v2, " < "

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    invoke-direct {v0, v1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw v0
.end method


# virtual methods
.method public end()I
    .registers 2

    .line 36
    iget v0, p0, Lfx/java/records34/Records34$Interval;->end:I

    return v0
.end method

.method public final equals(Ljava/lang/Object;)Z
    .registers 3
    .param p1, "o"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 36
    invoke-custom {p0, p1}, call_site_3("equals", (Lfx/java/records34/Records34$Interval;Ljava/lang/Object;)Z, Lfx/java/records34/Records34$Interval;, "start;end", instance-get@Lfx/java/records34/Records34$Interval;->start:I, instance-get@Lfx/java/records34/Records34$Interval;->end:I)@Ljava/lang/runtime/ObjectMethods;->bootstrap(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/TypeDescriptor;Ljava/lang/Class;Ljava/lang/String;[Ljava/lang/invoke/MethodHandle;)Ljava/lang/Object;

    move-result v0

    return v0
.end method

.method public final hashCode()I
    .registers 2

    .line 36
    invoke-custom {p0}, call_site_4("hashCode", (Lfx/java/records34/Records34$Interval;)I, Lfx/java/records34/Records34$Interval;, "start;end", instance-get@Lfx/java/records34/Records34$Interval;->start:I, instance-get@Lfx/java/records34/Records34$Interval;->end:I)@Ljava/lang/runtime/ObjectMethods;->bootstrap(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/TypeDescriptor;Ljava/lang/Class;Ljava/lang/String;[Ljava/lang/invoke/MethodHandle;)Ljava/lang/Object;

    move-result v0

    return v0
.end method

.method public length()I
    .registers 3

    .line 45
    iget v0, p0, Lfx/java/records34/Records34$Interval;->end:I

    iget v1, p0, Lfx/java/records34/Records34$Interval;->start:I

    sub-int/2addr v0, v1

    return v0
.end method

.method public shift(I)Lfx/java/records34/Records34$Interval;
    .registers 5
    .param p1, "by"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "by"
        }
    .end annotation

    .line 49
    new-instance v0, Lfx/java/records34/Records34$Interval;

    iget v1, p0, Lfx/java/records34/Records34$Interval;->start:I

    add-int/2addr v1, p1

    iget v2, p0, Lfx/java/records34/Records34$Interval;->end:I

    add-int/2addr v2, p1

    invoke-direct {v0, v1, v2}, Lfx/java/records34/Records34$Interval;-><init>(II)V

    return-object v0
.end method

.method public start()I
    .registers 2

    .line 36
    iget v0, p0, Lfx/java/records34/Records34$Interval;->start:I

    return v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 2

    .line 36
    invoke-custom {p0}, call_site_5("toString", (Lfx/java/records34/Records34$Interval;)Ljava/lang/String;, Lfx/java/records34/Records34$Interval;, "start;end", instance-get@Lfx/java/records34/Records34$Interval;->start:I, instance-get@Lfx/java/records34/Records34$Interval;->end:I)@Ljava/lang/runtime/ObjectMethods;->bootstrap(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/TypeDescriptor;Ljava/lang/Class;Ljava/lang/String;[Ljava/lang/invoke/MethodHandle;)Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method
