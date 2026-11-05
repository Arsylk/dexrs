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
    .registers 5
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

    if-lt p2, p1, :cond_0

    iput p1, p0, Lfx/java/records34/Records34$Interval;->start:I

    iput p2, p0, Lfx/java/records34/Records34$Interval;->end:I

    return-void

    .line 39
    :cond_0
    new-instance p0, Ljava/lang/IllegalArgumentException;

    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "end < start: "

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    const-string p2, " < "

    invoke-virtual {v0, p2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p1

    invoke-direct {p0, p1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw p0
.end method


# virtual methods
.method public end()I
    .registers 1

    .line 36
    iget p0, p0, Lfx/java/records34/Records34$Interval;->end:I

    return p0
.end method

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

    .line 36
    invoke-custom {p0, p1}, call_site_3("equals", (Lfx/java/records34/Records34$Interval;Ljava/lang/Object;)Z, Lfx/java/records34/Records34$Interval;, "start;end", instance-get@Lfx/java/records34/Records34$Interval;->start:I, instance-get@Lfx/java/records34/Records34$Interval;->end:I)@Ljava/lang/runtime/ObjectMethods;->bootstrap(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/TypeDescriptor;Ljava/lang/Class;Ljava/lang/String;[Ljava/lang/invoke/MethodHandle;)Ljava/lang/Object;

    move-result p0

    return p0
.end method

.method public final hashCode()I
    .registers 1

    .line 36
    invoke-custom {p0}, call_site_4("hashCode", (Lfx/java/records34/Records34$Interval;)I, Lfx/java/records34/Records34$Interval;, "start;end", instance-get@Lfx/java/records34/Records34$Interval;->start:I, instance-get@Lfx/java/records34/Records34$Interval;->end:I)@Ljava/lang/runtime/ObjectMethods;->bootstrap(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/TypeDescriptor;Ljava/lang/Class;Ljava/lang/String;[Ljava/lang/invoke/MethodHandle;)Ljava/lang/Object;

    move-result p0

    return p0
.end method

.method public length()I
    .registers 2

    .line 45
    iget v0, p0, Lfx/java/records34/Records34$Interval;->end:I

    iget p0, p0, Lfx/java/records34/Records34$Interval;->start:I

    sub-int/2addr v0, p0

    return v0
.end method

.method public shift(I)Lfx/java/records34/Records34$Interval;
    .registers 4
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

    iget p0, p0, Lfx/java/records34/Records34$Interval;->end:I

    add-int/2addr p0, p1

    invoke-direct {v0, v1, p0}, Lfx/java/records34/Records34$Interval;-><init>(II)V

    return-object v0
.end method

.method public start()I
    .registers 1

    .line 36
    iget p0, p0, Lfx/java/records34/Records34$Interval;->start:I

    return p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 1

    .line 36
    invoke-custom {p0}, call_site_5("toString", (Lfx/java/records34/Records34$Interval;)Ljava/lang/String;, Lfx/java/records34/Records34$Interval;, "start;end", instance-get@Lfx/java/records34/Records34$Interval;->start:I, instance-get@Lfx/java/records34/Records34$Interval;->end:I)@Ljava/lang/runtime/ObjectMethods;->bootstrap(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/TypeDescriptor;Ljava/lang/Class;Ljava/lang/String;[Ljava/lang/invoke/MethodHandle;)Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method
